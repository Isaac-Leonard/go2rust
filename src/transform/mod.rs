pub mod context;
pub mod expressions;
pub mod statements;
pub mod types;

use std::{collections::HashMap, path::PathBuf};

use context::TransformContext;
use expressions::convert_expr;
use statements::convert_block_stmt;
use types::{convert_go_type, convert_named_type, convert_type_element, convert_unnamed_type};

use crate::{
    ast::{
        Call, ConstSpec, Decl, Declaration, Expression, File, FuncDecl, FuncType, Ident, Import,
        NameType, Package, ParameterSpec, Type, TypeSpec, VarSpec,
    },
    global_data::Settings,
    type_inference::{
        Context, GoType, ScopeKind, resolve_to_base_type, type_assignment::is_iota_generator,
        type_has_lifetime,
    },
    utils::copy_dir_all,
};

pub fn convert_project(
    program: HashMap<String, Package>,
    context: &mut Context,
    input_path: PathBuf,
    output_path: PathBuf,
    settings: &mut Settings,
) -> Result<(), String> {
    assert_eq!(context.scope.borrow().kind, ScopeKind::Universe);

    if let Some(go_stdlib) = &settings.go_stdlib {
        copy_dir_all(go_stdlib, output_path.join("go_stdlib")).unwrap();
    };

    let package_content = if settings.go_stdlib.is_some() {
        "[workspace]\nmembers = [\"go_stdlib\"]\n[package]\nname = \"transformed_go\"\nversion = \"0.0.1\"\nedition = \"2024\"\n[dependencies]\ngo_stdlib = { \"path\" = \"./go_stdlib\" }\n"
    } else {
        "[package]\nname = \"transformed_go\"\nversion = \"0.0.1\"\nedition = \"2024\"\n"
    };
    std::fs::write(output_path.join("Cargo.toml"), package_content).unwrap();

    let output_path = output_path.join("src");
    std::fs::create_dir(&output_path).unwrap();
    for (path, package) in program {
        let package_path = PathBuf::from(path).canonicalize().unwrap();
        let output_path = output_path.canonicalize().unwrap();
        let input_path = input_path.canonicalize().unwrap();
        let path = output_path
            .components()
            .chain(
                package_path
                    .components()
                    .skip(input_path.components().count()),
            )
            .collect::<PathBuf>();
        println!(
            "writing package {} to {}",
            package.name.as_str(),
            path.to_string_lossy()
        );
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        convert_package(package, &mut context.next_scope().unwrap(), &path, settings)?;
    }
    Ok(())
}

pub fn convert_package(
    package: Package,
    context: &mut Context,
    path: &PathBuf,
    settings: &mut Settings,
) -> Result<(), String> {
    assert_eq!(context.scope.borrow().kind, ScopeKind::Package);
    let files = package
        .files
        .iter()
        .map(|p| {
            p.path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .trim_suffix(".go")
                .to_string()
        })
        .map(|module| transform_ident(&Ident { name: module }));
    let mods = files
        .clone()
        .map(|module| format!("mod {module};"))
        .collect::<Vec<_>>()
        .join("\n");

    let uses = files
        .map(|module| format!("pub use {module}::*;"))
        .collect::<Vec<_>>()
        .join("\n");
    let mod_file = format!("{mods}\n{uses}");
    let mod_path = path.join("mod.rs");
    println!("Writing file {}", mod_path.to_string_lossy());

    std::fs::write(mod_path, mod_file).unwrap();
    for file in package.files {
        let mut go_path = file.path.clone();
        go_path.set_extension("rs");
        let name = go_path.file_name().unwrap();
        let path = path.join(name);
        println!("Writing file {}", path.to_string_lossy());
        convert_file(
            file,
            &mut context.next_scope().unwrap(),
            |content| std::fs::write(path, content).map_err(|e| e.to_string()),
            settings,
        )?;
    }
    Ok(())
}

pub fn convert_file(
    file: File,
    context: &mut Context,
    write: impl FnOnce(String) -> Result<(), String>,
    settings: &mut Settings,
) -> Result<(), String> {
    eprintln!("Transforming file {}", file.path.to_string_lossy());
    assert_eq!(context.scope.borrow().kind, ScopeKind::File);
    let content = convert_source(file, context, settings)?;
    // We insert this here because we don't want to put it in if we're converting a single file.
    let content = format!("use super::*;\n\n{content}");
    write(content)
}

pub fn convert_source(
    file: File,
    context: &mut Context,
    settings: &mut Settings,
) -> Result<String, String> {
    assert_eq!(context.scope.borrow().kind, ScopeKind::File);
    let declarations = file
        .decl
        .iter()
        .map(|decl| convert_decl(decl, context, settings))
        .collect::<Result<Vec<_>, _>>()?;
    let mut source = declarations.join("\n");

    if settings.go_stdlib.is_some() {
        source = format!("use go_stdlib::*;\n{source}");
    }
    Ok(source)
}

fn convert_import(import: &Import, _context: &mut Context) -> Result<String, String> {
    let name = (import.name.as_ref().map(transform_ident))
        .or_else(|| (import.path.value.split('/').next_back()).map(str::to_string));
    if let Some(name) = name {
        Ok(format!("use {name}::*;"))
    } else {
        Err(format!("Not a valid package {}", import.path.value))
    }
}

fn convert_decl(
    decl: &Declaration,
    context: &mut Context,
    settings: &mut Settings,
) -> Result<String, String> {
    match decl {
        Declaration::Type(type_decl) => Ok(convert_type_decl(type_decl, context, settings)),
        Declaration::Function(func_decl) => Ok(convert_function(func_decl, context, settings)),
        Declaration::Const(const_decl) => Ok(convert_const_decl(const_decl, context, settings)),
        Declaration::Variable(var_decl) => {
            Ok(convert_variable_decl(var_decl, true, context, settings))
        }
    }
}

fn convert_function(func: &FuncDecl, context: &mut Context, settings: &mut Settings) -> String {
    eprintln!("Transforming function {}", func.name.as_str());
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::FunctionDecl);
    let (signature, initialisation_code) = convert_function_signature(
        &transform_ident(&func.name),
        &func.recv,
        &func.typ,
        context,
        settings,
        false,
    );
    let recv = &func.recv;

    let pub_decl = if func.name.as_str().chars().next().unwrap().is_uppercase() || recv.is_some() {
        "pub "
    } else {
        ""
    };

    let default_function_return = func
        .typ
        .result
        .iter()
        .flat_map(|param| param.identifiers.iter())
        .cloned()
        .collect::<Vec<_>>();
    let default_function_return = if default_function_return.is_empty() {
        None
    } else {
        Some(default_function_return)
    };
    let transform_context = TransformContext {
        default_function_return,
    };
    let docs = func
        .docs
        .iter()
        .map(|doc| doc.text.to_string() + "\n")
        .collect::<Vec<_>>()
        .join("");
    let func = if let Some(body) = &func.body {
        let mut statements = convert_block_stmt(body, context, settings, &transform_context);
        // We insert the initialisation code like variables that in go are declared in the function result at the top of the rust function body, after the opening brace.
        statements.insert_str(1, initialisation_code.as_str());
        // Note that `convert_block_stmt` wraps the block in braces so we don't need to wrap the body of the function in braces here
        format!("{docs}{pub_decl}{signature}{statements}")
    } else {
        // If there is no function body then the function must be declared externally so we do the best to do the same in rust.
        format!("unsafe extern \"C\" {{{docs}{pub_decl}{signature};}}")
    };
    if let Some(recv) = recv {
        let recv_type = &recv[0].typ;
        // We need this so we don't generate lifetimes when we're just looking at the implementation on pointer types rather then if the type is a pointer.
        let lifetime_type = match recv_type {
            Type::Pointer(ptr_type) => &*ptr_type.typ,
            typ => typ,
        };
        let lifetime = type_has_lifetime(lifetime_type, context)
            .then_some("<'a>")
            .unwrap_or_default();

        let recv_type = match recv_type {
            Type::Name(_) => recv_type,
            Type::Pointer(typ) => &*typ.typ,
            _ => unreachable!(
                "Reciever types can only be a defined type or pointer to a defined type"
            ),
        };
        let recv_type = convert_unnamed_type(recv_type, context, settings, false, false).typ;
        format!("impl {lifetime}{recv_type}{lifetime} {{\n{func}\n}}")
    } else {
        func
    }
}

// Returns the rust function signature as the first argument and any code that needs to be inserted at the top of the function scope for the second argument, such as variable declarations from named_returns.
pub fn convert_function_signature(
    // This name must already have been transformed to be safe for rust
    name: &str,
    recv: &Option<Vec<ParameterSpec>>,
    func: &FuncType,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
) -> (String, String) {
    let mut type_params = vec![];
    let mut extras = vec![];
    for arg in &func.typ_params {
        let typ =
            convert_type_element(&arg.constraint, context, settings, infered).add_to(&mut extras);
        for name in &arg.name {
            let name = transform_ident(name);
            type_params.push(format!("{name}: {typ}"));
        }
    }

    let type_params = if !type_params.is_empty() {
        let types = type_params.join(", ");
        format!("<{types}>")
    } else {
        String::new()
    };

    let mut params = vec![];
    for param in &func.params {
        let typ =
            convert_unnamed_type(&param.typ, context, settings, infered, false).add_to(&mut extras);

        match param.identifiers.as_slice() {
            [] => {
                // We convert variadic parameters into vectors for now
                if param.variadic {
                    params.push(format!("_: Vec<{typ}>"));
                } else {
                    params.push(format!("_: {typ}"));
                }
            }
            [name] => {
                let name = transform_ident(name);
                // We convert variadic parameters into vectors for now
                if param.variadic {
                    params.push(format!("{name}: Vec<{typ}>"));
                } else {
                    params.push(format!("{name}: {typ}"));
                }
            }
            names => {
                for (index, name) in names.iter().enumerate() {
                    let name = transform_ident(name);
                    // We convert variadic parameters into vectors for now
                    if param.variadic && index == names.len() - 1 {
                        params.push(format!("{name}: Vec<{typ}>"));
                    } else {
                        params.push(format!("{name}: {typ}"));
                    }
                }
            }
        };
    }
    let mut initialisation = vec![];
    if let Some(recv) = recv {
        let name = recv[0].identifiers.first().map(transform_ident);
        // I suspect having mut here for pointers makes little difference but maybe it'll help sometimes.
        match &recv[0].typ {
            Type::Pointer(_) => params.insert(0, "&mut self".to_string()),
            _ => params.insert(0, "&self".to_string()),
        };
        if let Some(name) = name {
            // This lets us declare methods properly without having to rename all the references to the named go self variable as rust doesn't allow custom names here properly.
            initialisation.push(format!("let mut {name} = self;"))
        }
    }
    let params = params.join(", ");

    let mut result = vec![];
    for res in &func.result {
        let typ =
            convert_unnamed_type(&res.typ, context, settings, infered, false).add_to(&mut extras);
        // unnamed
        if res.identifiers.is_empty() {
            result.push(typ.clone());
        } else {
            for name in &res.identifiers {
                let name = transform_ident(name);
                result.push(typ.clone());
                initialisation.push(format!("\nlet mut {name}: {typ} = Default::default();"));
            }
        }
    }

    let result = match result.as_slice() {
        [] => String::new(),
        [res] => format!("->{res}"),
        res => {
            let res = res.join(", ");
            format!("->({res})")
        }
    };

    (
        format!("fn {name}{type_params}({params}){result}"),
        initialisation.join(""),
    )
}

fn convert_type_decl(
    type_d: &Decl<TypeSpec>,
    context: &mut Context,
    settings: &mut Settings,
) -> String {
    let mut type_decls = vec![];
    for spec in &type_d.specs {
        if !spec.params.is_empty() {
            // TODO We need to put these parameters into the outputed type definition.
            context.next_scope().unwrap();
        };
        type_decls.extend(convert_named_type(
            &transform_ident(&spec.name),
            &spec.typ,
            spec.alias,
            context,
            settings,
        ));
    }
    type_decls.join("\n")
}

pub fn convert_const_decl(
    const_decl: &Decl<ConstSpec>,
    context: &mut Context,
    settings: &mut Settings,
) -> String {
    let mut extras = vec![];
    let mut declarations = vec![];
    if is_iota_generator(const_decl, context) {
        // TODO We should probably be converting these to rust enums but there's currently not a clean way to do it.
        if let [Expression::Ident(name)] = &const_decl.specs[0].values.as_slice()
            && name.as_str() == "iota"
        {
            let typ = const_decl.specs[0].typ.clone().unwrap_or_else(|| {
                Type::Name(NameType::Ident(Ident {
                    name: "int".to_string(),
                }))
            });
            let typ =
                convert_unnamed_type(&typ, context, settings, false, false).add_to(&mut extras);
            let typ = format!(": {typ}");
            return const_decl
                .specs
                .iter()
                .flat_map(|spec| {
                    spec.name.iter().map(|name| {
                        let pub_decl = if name.as_str().chars().next().unwrap().is_uppercase() {
                            "pub "
                        } else {
                            ""
                        };
                        let name = transform_ident(name);
                        (pub_decl, name)
                    })
                })
                .enumerate()
                .map(|(value, (pub_decl, name))| format!("{pub_decl}const {name}{typ} = {value};"))
                .collect::<Vec<_>>()
                .join("\n");
        }
        if let [Expression::Call(Call { args, func, .. })] = &const_decl.specs[0].values.as_slice()
            && let [Expression::Ident(name)] = args.as_slice()
            && name.as_str() == "iota"
        {
            let func = convert_expr(func, &GoType::Unknown, context, settings).add_to(&mut extras);
            let (typ, mut context) = const_decl.specs[0]
                .typ
                .clone()
                .map(|typ| (GoType::Declared(typ), context.clone()))
                .unwrap_or_else(|| {
                    context.get_variable_or_unknown(const_decl.specs[0].name[0].as_str())
                });
            let typ = convert_go_type(typ, &mut context, settings, false).add_to(&mut extras);
            let typ = format!(": {typ}");
            return const_decl
                .specs
                .iter()
                .flat_map(|spec| {
                    spec.name.iter().map(|name| {
                        let pub_decl = if name.as_str().chars().next().unwrap().is_uppercase() {
                            "pub "
                        } else {
                            ""
                        };
                        let name = transform_ident(name);
                        (pub_decl, name)
                    })
                })
                .enumerate()
                .map(|(value, (pub_decl, name))| {
                    format!("{pub_decl}const {name}{typ} = {func}({value});")
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
    }

    for spec in &const_decl.specs {
        let typ = if let Some(typ) = &spec.typ {
            let typ =
                convert_unnamed_type(typ, context, settings, false, false).add_to(&mut extras);
            if typ == "String" {
                format!(": &str")
            } else {
                format!(": {typ}")
            }
        } else {
            let typ = context
                .get_local_variable(spec.name[0].as_str())
                .unwrap_or_default();
            let typ = convert_go_type(typ, context, settings, false).add_to(&mut extras);
            if typ == "String" {
                format!(": &str")
            } else {
                format!(": {typ}")
            }
        };
        for (name, value) in spec.name.iter().zip(spec.values.iter()) {
            let pub_decl = if name.as_str().chars().next().unwrap().is_uppercase() {
                "pub "
            } else {
                ""
            };
            let name = transform_ident(name);
            // We don't pass through a proper type here because we don't want string literals to be converted to rust allocated strings if they are constant.
            let value =
                convert_expr(value, &GoType::Unknown, context, settings).add_to(&mut extras);
            declarations.push(format!("{pub_decl}const {name}{typ} = {value};"))
        }
    }
    extras.extend(declarations);
    extras.join("\n")
}

/// Converts variable declarations to rust syntax.
/// This currently only outputs variables declared as static mut such as:
/// ```
/// static mut variable=value;
/// ```
/// This means that global variables are not yet properly supported and all variables are treated as mutable.
/// This function does not perform any type inference so will only output types on variables if they are present in the original Go source.
/// Multi variable declarations are split into multiple single variable declarations in rust.
///
/// Note This does not yet output declarations for anonymous types.
pub fn convert_variable_decl(
    var_decl: &Decl<VarSpec>,
    global: bool,
    context: &mut Context,
    settings: &mut Settings,
) -> String {
    let mut extras = vec![];
    let mut declarations = vec![];
    for spec in &var_decl.specs {
        // TODO fix this
        let (typ, expected_type) = if let Some(typ) = &spec.typ {
            (
                convert_unnamed_type(typ, context, settings, false, false).add_to(&mut extras),
                resolve_to_base_type(GoType::Declared(typ.clone()), context.clone()),
            )
        } else {
            let (typ, mut context) = context.get_variable_or_unknown(spec.name[0].as_str());
            (
                convert_go_type(typ.clone(), &mut context, settings, false).add_to(&mut extras),
                resolve_to_base_type(typ, context),
            )
        };
        let typ = format!(": {typ}");
        if spec.values.is_empty() {
            for name in &spec.name {
                let pub_decl = if name.as_str().chars().next().unwrap().is_uppercase() {
                    "pub "
                } else {
                    ""
                };
                let name = transform_ident(name);
                let rust_decl = if global {
                    format!("{pub_decl}static mut {name}{typ} = Default::default();")
                } else {
                    format!("let mut {name}{typ} = Default::default();")
                };
                declarations.push(rust_decl)
            }
        } else {
            for (name, value) in spec.name.iter().zip(spec.values.iter()) {
                let pub_decl = if name.as_str().chars().next().unwrap().is_uppercase() {
                    "pub "
                } else {
                    ""
                };
                let (expected_type, expected_context) =
                    context.get_variable_or_unknown(name.as_str());
                let expected_type = resolve_to_base_type(expected_type, expected_context).0;
                let name = transform_ident(name);
                let value =
                    convert_expr(value, &expected_type, context, settings).add_to(&mut extras);
                let rust_decl = if global {
                    format!("{pub_decl}static mut {name}{typ} = {value};")
                } else {
                    format!("let mut {name}{typ} = {value};")
                };
                declarations.push(rust_decl)
            }
        }
    }

    extras.extend(var_decl.docs.iter().map(|doc| doc.text.to_string()));
    extras.extend(declarations);
    extras.join("\n")
}

/// Replaces names that are rust keywords with a safe replacement.
pub fn transform_ident(ident: &Ident) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "fn", "for", "if", "impl", "in", "let", "match", "mod", "move", "mut", "pub",
        "ref", "return", "self", "Self", "static", "struct", "super", "trait", "type", "unsafe",
        "use", "where", "while", "abstract", "become", "box", "do", "final", "gen", "macro",
        "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
    ];
    let name = ident.as_str();
    if KEYWORDS.contains(&name) {
        format!("r#{name}")
    } else {
        match name {
            "_" => "__",
            "loop" => "loop_",
            name => name,
        }
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gosyn::Parser;

    use crate::type_inference::scope_resolution::find_idents_in_file;
    use crate::type_inference::type_assignment::infer_types_for_file;
    use crate::{Context, global_data::Settings, transform::convert_source, type_inference::Scope};

    /// Transforms the golang string into rust then asserts that it is exactly equal to the given rust string.
    fn assert_transformation(golang: &str, rust: &str) {
        let mut parser = Parser::from(golang);
        let file = parser
            .parse_file()
            .inspect_err(|e| eprintln!("{e:?}"))
            .unwrap()
            .into();
        let scope = Rc::new(RefCell::new(Scope::new_universe()));
        find_idents_in_file(&file, &mut scope.borrow_mut());
        infer_types_for_file(
            &file,
            &mut Context::new(scope.clone()).next_scope().unwrap(),
        );
        let res = convert_source(
            file,
            &mut Context::new(scope).next_scope().unwrap(),
            &mut Settings::default(),
        )
        .unwrap();
        assert_eq!(res, rust);
    }
}
