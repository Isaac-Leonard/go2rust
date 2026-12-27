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
    let func = if let Some(body) = &func.body {
        let mut statements = convert_block_stmt(body, context, settings, &transform_context);
        // We insert the initialisation code like variables that in go are declared in the function result at the top of the rust function body, after the opening brace.
        statements.insert_str(1, initialisation_code.as_str());
        // Note that `convert_block_stmt` wraps the block in braces so we don't need to wrap the body of the function in braces here
        format!("{pub_decl}{signature}{statements}")
    } else {
        // If there is no function body then the function must be declared externally so we do the best to do the same in rust.
        format!("unsafe extern \"C\" {{{pub_decl}{signature};}}")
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

    use crate::hooks::apply::pre;
    use crate::hooks::pre::{
        replace_make_with_default, return_slice_to_vec, transform_switches_with_fallthrough_to_if,
    };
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

    #[test]
    fn transform_empty_struct_type() {
        assert_transformation(
            "package main;\ntype test struct {}",
            "#[derive(Default)]\nstruct test{\n\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_named_fields() {
        assert_transformation(
            "package main;\ntype test struct {first i64; second string}",
            "#[derive(Default)]\nstruct test{\npub first: i64,\npub second: string,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_named_fields_with_generic() {
        assert_transformation(
            "package main;\ntype test struct {first i64; second t[string]}",
            "#[derive(Default)]\nstruct test{\npub first: i64,\npub second: t<string>,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_named_fields_with_multi_generics() {
        assert_transformation(
            "package main;\ntype test struct {first i64; second t[string,i32, fourth[fifth,sixth]]}",
            "#[derive(Default)]\nstruct test{\npub first: i64,\npub second: t<string, i32, fourth<fifth, sixth>>,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_unnamed_fields() {
        assert_transformation(
            "package main;\ntype test struct {i64; string}",
            "#[derive(Default)]\nstruct test{\npub i64: i64,\npub string: string,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_qualified_unnamed_fields() {
        assert_transformation(
            "package main;\ntype test struct {i64; t.second}",
            "#[derive(Default)]\nstruct test{\npub i64: i64,\npub second: t::second,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_unnamed_fields_with_generics() {
        assert_transformation(
            "package main;\ntype test struct {i64; t[third]}",
            "#[derive(Default)]\nstruct test{\npub i64: i64,\npub t: t<third>,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_unnamed_fields_with_multi_generics() {
        assert_transformation(
            "package main;\ntype test struct {i64; t[third, fourth, fifth.sixth]}",
            "#[derive(Default)]\nstruct test{\npub i64: i64,\npub t: t<third, fourth, fifth::sixth>,\n}",
        );
    }

    #[test]
    fn transform_struct_type_with_qualified_unnamed_fields_with_generics() {
        assert_transformation(
            "package main;\ntype test struct {i64; t.second[third]}",
            "#[derive(Default)]\nstruct test{\npub i64: i64,\npub second: t::second<third>,\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_no_params_or_result() {
        assert_transformation("package main;\nfunc test () {}", "fn test(){\n\n}");
    }

    #[test]
    fn transform_func_decl_with_single_named_params_and_no_result() {
        assert_transformation(
            "package main;\nfunc test (count i64) {}",
            "fn test(count: i64){\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_multi_name_single_type_params_and_no_result() {
        assert_transformation(
            "package main;\nfunc test (a, b i64) {}",
            "fn test(a: i64, b: i64){\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_multi_name_multi_type_params_and_no_result() {
        assert_transformation(
            "package main;\nfunc test (first string, second i64) {}",
            "fn test(first: string, second: i64){\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_no_params_and_single_unnamed_result() {
        assert_transformation(
            "package main;\nfunc test ()string {}",
            "fn test()->string{\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_no_params_and_multi_unnamed_result() {
        assert_transformation(
            "package main;\nfunc test ()(string,error) {}",
            "fn test()->(string, error){\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_no_params_and_single_named_result() {
        assert_transformation(
            "package main;\nfunc test ()(name string) {}",
            "fn test()->string{\nlet mut name: string = Default::default();\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_no_params_and_multi_named_single_type_result() {
        assert_transformation(
            "package main;\nfunc test ()(first, last string) {}",
            "fn test()->(string, string){\nlet mut first: string = Default::default();\nlet mut last: string = Default::default();\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_no_params_or_result_or_body() {
        assert_transformation(
            "package main;\nfunc test ()",
            "unsafe extern \"C\" {fn test();}",
        );
    }

    #[test]
    fn transform_func_decl_with_params_and_result_with_simple_binary_expression() {
        assert_transformation(
            "package main;\nfunc test (a, b int)int{a+b}",
            "fn test(a: int, b: int)->int{\na + b\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_and_result_with_simple_binary_expression_on_int_literals() {
        assert_transformation(
            "package main;\nfunc test ()int{1+2}",
            "fn test()->int{\n1 + 2\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_and_result_with_simple_binary_expression_on_string_literals() {
        assert_transformation(
            "package main;\nfunc test ()int{\"hello\" + \"world\"}",
            "fn test()->int{\n\"hello\" + &\"world\"\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_result_with_binary_expression_with_parens() {
        assert_transformation(
            "package main;\nfunc test ()int{1+(2+3)}",
            "fn test()->int{\n1 + (2 + 3)\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_slice_param() {
        assert_transformation(
            "package main;\nfunc test (arg []first){\n\n}",
            "fn test(arg: &[first]){\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_array_param() {
        assert_transformation(
            "package main;\nfunc test (arg [5]first){\n\n}",
            "fn test(arg: [first; 5]){\n\n}",
        );
    }

    #[test]
    fn transform_func_decl_with_map_param() {
        assert_transformation(
            "package main;\nfunc test (arg map[int]string){\n\n}",
            "fn test(arg: HashMap<int, string>){\n\n}",
        );
    }

    #[test]
    fn transform_block_statements() {
        assert_transformation(
            "package main;\nfunc test (){a+b;{c+d;}e+f}",
            "fn test(){\na + b;\n{\nc + d\n};\ne + f\n}",
        );
    }

    #[test]
    fn transform_func_with_return_statement_single() {
        assert_transformation(
            "package main;\nfunc test ()int{a+b;return c+d}",
            "fn test()->int{\na + b;\nreturn c + d;\n}",
        );
    }

    #[test]
    fn transform_func_with_return_statement_multi() {
        assert_transformation(
            "package main;\nfunc test ()(int, string){a+b;return c+d, \"hello\"}",
            "fn test()->(int, string){\na + b;\nreturn (c + d, \"hello\");\n}",
        );
    }

    #[test]
    fn transform_func_with_return_statement_named_multi() {
        assert_transformation(
            "package main;\nfunc test ()(count int, err error){a+b;return count, error}",
            "fn test()->(int, error){\nlet mut count: int = Default::default();\nlet mut err: error = Default::default();\na + b;\nreturn (count, error);\n}",
        );
    }

    #[test]
    fn transform_func_with_simple_assign_statement() {
        assert_transformation("package main;\nfunc test (){a=b}", "fn test(){\na = b\n}");
    }

    #[test]
    fn transform_func_with_multi_assign_statement() {
        assert_transformation(
            "package main;\nfunc test (){a, b=c, d}",
            "fn test(){\n(a, b) = (c, d)\n}",
        );
    }

    #[test]
    fn transform_func_with_plus_assign_statement() {
        assert_transformation("package main;\nfunc test (){a+=b}", "fn test(){\na += b\n}");
    }

    #[test]
    fn transform_func_with_simple_type_assertion_expression() {
        assert_transformation(
            "package main;\nfunc test (){mytype.(int)}",
            "fn test(){\nmytype.as_type::<int>()\n}",
        );
    }

    #[test]
    fn transform_func_with_simple_call_expression() {
        assert_transformation(
            "package main;\nfunc test (){myfunc()}",
            "fn test(){\nmyfunc()\n}",
        );
    }

    #[test]
    fn transform_func_with_call_expression_with_arguments() {
        assert_transformation(
            "package main;\nfunc test (){myfunc(a,b)}",
            "fn test(){\nmyfunc(a, b)\n}",
        );
    }

    #[test]
    fn transform_short_variable_declaration() {
        assert_transformation(
            "package main;\nfunc test (){a:=5}",
            "fn test(){\nlet mut a = 5;\n}",
        );
    }

    #[test]
    fn transform_short_variable_declaration_with_multi_name() {
        assert_transformation(
            "package main;\nfunc test (){ok, err:=calculate()}",
            "fn test(){\nlet (mut ok, mut err) = calculate();\n}",
        );
    }

    #[test]
    fn transform_short_variable_declaration_with_multi_name_and_expression() {
        assert_transformation(
            "package main;\nfunc test (){ok, err:=2, 5}",
            "fn test(){\nlet (mut ok, mut err) = (2, 5);\n}",
        );
    }

    #[test]
    fn transform_simple_if_statement() {
        assert_transformation(
            "package main;\nfunc test (){if a>b{do_thing()}}",
            "fn test(){\nif a > b {\ndo_thing()\n}\n}",
        );
    }

    #[test]
    fn transform_if_statement_with_else() {
        assert_transformation(
            "package main;\nfunc test (){if a>b{do_thing()}else {do_other_thing()};}",
            "fn test(){\nif a > b {\ndo_thing()\n} else {\ndo_other_thing()\n}\n}",
        );
    }

    #[test]
    fn transform_if_statement_with_if_else() {
        assert_transformation(
            "package main;\nfunc test (){if a>b{do_thing()}else if a<b {do_other_thing()} else{do_another_thing()};}",
            "fn test(){\nif a > b {\ndo_thing()\n} else if a < b {\ndo_other_thing()\n} else {\ndo_another_thing()\n}\n}",
        );
    }

    #[test]
    fn transform_if_statement_with_else_and_init() {
        assert_transformation(
            "package main;\nfunc test (){if a,b:=calc(); a>b{do_thing()}else {do_other_thing()};}",
            "fn test(){\n{\nlet (mut a, mut b) = calc();;\nif a > b {\ndo_thing()\n} else {\ndo_other_thing()\n}\n}\n}",
        );
    }

    #[test]
    fn transform_if_statement_with_else_and_non_decl_init() {
        assert_transformation(
            "package main;\nfunc test (){if a=calc(); a>b{do_thing()}else {do_other_thing()};}",
            "fn test(){\n{\na = calc();\nif a > b {\ndo_thing()\n} else {\ndo_other_thing()\n}\n}\n}",
        );
    }

    #[test]
    fn transform_function_literal() {
        assert_transformation(
            "package main;\nfunc test (){a=func(a, b i64){a+b}}",
            "fn test(){\na = |a: i64, b: i64|{\na + b\n}\n}",
        );
    }

    #[test]
    fn transform_simple_selector() {
        assert_transformation(
            "package main;\nfunc test (box square){box.side_length}",
            "fn test(r#box: square){\nr#box.side_length\n}",
        );
    }

    #[test]
    fn transform_selector_after_call() {
        assert_transformation(
            "package main;\nfunc test (){get_box().side_length}",
            "fn test(){\nget_box().side_length\n}",
        );
    }

    #[test]
    fn transform_call_from_selector() {
        assert_transformation(
            "package main;\nfunc test (box square){box.side_length()}",
            "fn test(r#box: square){\nr#box.side_length()\n}",
        );
    }

    #[test]
    fn transform_simple_index() {
        assert_transformation(
            "package main;\nfunc test (arr []things){arr[0]}",
            "fn test(arr: &[things]){\narr[0]\n}",
        );
    }

    #[test]
    fn transform_index_after_call() {
        assert_transformation(
            "package main;\nfunc test (){get_array()[index]}",
            "fn test(){\nget_array()[index as usize]\n}",
        );
    }

    #[test]
    fn transform_call_from_index() {
        assert_transformation(
            "package main;\nfunc test (funcs []func_t){funcs[0]()}",
            "fn test(funcs: &[func_t]){\nfuncs[0]()\n}",
        );
    }

    #[test]
    fn transform_empty_for_loop() {
        assert_transformation(
            "package main;\nfunc test (){for{}}",
            "fn test(){\nloop {\n\n}\n}",
        );
    }

    #[test]
    fn transform_for_loop_with_cond() {
        assert_transformation(
            "package main;\nfunc test (){for i<10 {}}",
            "fn test(){\nwhile i < 10{\n\n}\n}",
        );
    }

    #[test]
    fn transform_for_loop_with_init_and_cond() {
        assert_transformation(
            "package main;\nfunc test (){for i:=0; i<10; {}}",
            "fn test(){\n{\nlet mut i = 0;\nwhile i < 10{\n\n}\n}\n}",
        );
    }

    #[test]
    fn transform_for_loop_with_init_and_cond_and_post() {
        assert_transformation(
            "package main;\nfunc test (){for i:=0; i<10;i+=1 {}}",
            "fn test(){\n{\nlet mut i = 0;\nwhile i < 10{\n{\n\n};\ni += 1\n}\n}\n}",
        );
    }

    #[test]
    fn transform_empty_struct_literal() {
        assert_transformation(
            "package main;\nfunc test (){Point{}}",
            "fn test(){\nPoint {\n\n}\n}",
        );
    }

    #[test]
    fn transform_empty_struct_literal_with_qualified_name() {
        assert_transformation(
            "package main;\nfunc test (){external_package.Point{}}",
            "fn test(){\nexternal_package::Point {\n\n}\n}",
        );
    }

    #[test]
    fn transform_empty_struct_literal_with_type_argument() {
        assert_transformation(
            "package main;\nfunc test (){Point[t]{}}",
            "fn test(){\nPoint {\n\n}\n}",
        );
    }

    #[test]
    fn transform_struct_literal_with_named_fields() {
        assert_transformation(
            "package main;\nfunc test (){Point{x:4,y:2}}",
            "fn test(){\nPoint {\nx: 4,\ny: 2,\n}\n}",
        );
    }

    #[test]
    fn transform_struct_literal_with_unnamed_fields() {
        assert_transformation(
            "package main;\nfunc test (){Point{4,2}}",
            "fn test(){\nPoint::new(4, 2)\n}",
        );
    }

    #[test]
    fn transform_map_literal_empty() {
        assert_transformation(
            "package main;\nfunc test (){map[string]int{}}",
            "fn test(){\n{\nlet mut map = HashMap::<string, int>::new();\n\nmap\n}\n}",
        );
    }

    #[test]
    fn transform_map_literal_with_elements() {
        assert_transformation(
            "package main;\nfunc test (){map[string]int{\"first\":1,\"second\":2}}",
            "fn test(){\n{\nlet mut map = HashMap::<string, int>::new();\nmap.insert(\"first\".to_string(), 1);\nmap.insert(\"second\".to_string(), 2);\nmap\n}\n}",
        );
    }

    #[test]
    fn transform_array_literal_empty() {
        assert_transformation(
            "package main;\nfunc test (){[0]int{}}",
            "fn test(){\n{\nlet array: [int; 0] = [];\narray\n}\n}",
        );
    }

    #[test]
    fn transform_array_literal_with_elements() {
        assert_transformation(
            "package main;\nfunc test (){[2]int{4,5}}",
            "fn test(){\n{\nlet array: [int; 2] = [4, 5];\narray\n}\n}",
        );
    }

    #[test]
    fn transform_slice_literal_empty() {
        assert_transformation("package main;\nfunc test (){[]int{}}", "fn test(){\n&[]\n}");
    }

    #[test]
    fn transform_slice_literal_with_elements() {
        assert_transformation(
            "package main;\nfunc test (){[]int{4,5}}",
            "fn test(){\n&[4, 5]\n}",
        );
    }

    #[test]
    fn transform_unary_sub() {
        assert_transformation("package main;\nfunc test (){-4}", "fn test(){\n-4\n}");
    }

    #[test]
    fn transform_reference() {
        assert_transformation(
            "package main;\nfunc test (){y:=&x}",
            "fn test(){\nlet mut y = &mut x;\n}",
        );
    }

    #[test]
    fn transform_pointer_dereference() {
        assert_transformation(
            "package main;\nfunc test (){y:=*x}",
            "fn test(){\nlet mut y = *x;\n}",
        );
    }

    #[test]
    fn transform_method_declaration_with_unnamed_reciever() {
        assert_transformation(
            "package main;\nfunc(Box) test (){}",
            "impl Box {\npub fn test(&self){\n\n}\n}",
        );
    }

    #[test]
    fn transform_method_declaration_with_unnamed_reciever_on_pointer() {
        assert_transformation(
            "package main;\nfunc(*Box) test (){}",
            "impl Box {\npub fn test(&mut self){\n\n}\n}",
        );
    }

    #[test]
    fn transform_method_declaration_with_named_reciever() {
        assert_transformation(
            "package main;\nfunc(b Box) test (){}",
            "impl Box {\npub fn test(&self){let mut b = self;\n\n}\n}",
        );
    }

    #[test]
    fn transform_pointer_type() {
        assert_transformation(
            "package main;\nfunc test (b *Box){}",
            "fn test(b: &mut Box){\n\n}",
        );
    }

    #[test]
    fn transform_paren_type() {
        assert_transformation(
            "package main;\nfunc test (b (Box)){}",
            "fn test(b: (Box)){\n\n}",
        );
    }

    #[test]
    fn transform_func_type_empty() {
        assert_transformation(
            "package main;\nfunc test (f func()){}",
            "fn test(f: Box<dyn Fn()>){\n\n}",
        );
    }

    #[test]
    fn transform_func_type_with_unnamed_params() {
        assert_transformation(
            "package main;\nfunc test (f func(i64,string)){}",
            "fn test(f: Box<dyn Fn(i64, string)>){\n\n}",
        );
    }

    #[test]
    fn transform_func_type_with_named_params() {
        assert_transformation(
            "package main;\nfunc test (f func(first, second string)){}",
            "fn test(f: Box<dyn Fn(string, string)>){\n\n}",
        );
    }

    #[test]
    fn transform_func_type_with_return_type() {
        assert_transformation(
            "package main;\nfunc test (f func()string){}",
            "fn test(f: Box<dyn Fn()->string>){\n\n}",
        );
    }

    #[test]
    fn transform_simple_range_statement() {
        assert_transformation(
            "package main;\nfunc test (){ for i := range array {} }",
            "fn test(){\nfor i in array {\n\n}\n}",
        );
    }

    #[test]
    fn transform_range_statement_with_no_iteration_variables() {
        assert_transformation(
            "package main;\nfunc test (){ for range array {} }",
            "fn test(){\nfor _ in array {\n\n}\n}",
        );
    }

    #[test]
    fn transform_range_statement_iterating_integer() {
        assert_transformation(
            "package main;\nfunc test (){ for i := range 5 {} }",
            "fn test(){\nfor i in 0..5 {\n\n}\n}",
        );
    }

    #[test]
    fn transform_range_statement_with_key_and_val() {
        assert_transformation(
            "package main;\nfunc test (){ for k, v := range hashmap {} }",
            "fn test(){\nfor (k, v) in hashmap {\n\n}\n}",
        );
    }

    #[test]
    fn transform_const_single_with_type() {
        assert_transformation(
            "package main;\nconst pi float64=3.1415",
            "const pi: float64 = 3.1415;",
        );
    }

    #[test]
    fn transform_public_const_single_with_type() {
        assert_transformation(
            "package main;\nconst PI float64=3.1415",
            "pub const PI: float64 = 3.1415;",
        );
    }

    #[test]
    fn transform_const_two_with_type() {
        assert_transformation(
            "package main;\nconst ( pi float64=3.1415\ntau float64 = 6.2832 )",
            "const pi: float64 = 3.1415;\nconst tau: float64 = 6.2832;",
        );
    }

    #[test]
    fn transform_const_two_without_one_type() {
        assert_transformation(
            "package main;\nconst ( pi float64=3.1415\ntau = 6.2832 )",
            "const pi: float64 = 3.1415;\nconst tau: float = 6.2832;",
        );
    }

    #[test]
    fn transform_public_const_two_without_one_type() {
        assert_transformation(
            "package main;\nconst ( PI float64=3.1415\nTAU = 6.2832 )",
            "pub const PI: float64 = 3.1415;\npub const TAU: float = 6.2832;",
        );
    }

    #[test]
    fn transform_mixed_public_const_two_without_one_type() {
        assert_transformation(
            "package main;\nconst ( PI float64=3.1415\ntau = 6.2832 )",
            "pub const PI: float64 = 3.1415;\nconst tau: float = 6.2832;",
        );
    }

    #[test]
    fn transforms_const_iota_generator() {
        assert_transformation(
            "package main\ntype day int\nconst (\nmonday day=iota\ntuesday\nwednesday\n)",
            "#[derive(Default)]\nstruct day(int);\nconst monday: day = 0;\nconst tuesday: day = 1;\nconst wednesday: day = 2;",
        );
    }

    #[test]
    fn transforms_values_from_named_struct_types() {
        assert_transformation(
            "package main\ntype day int\nconst (\nmonday = day(iota)\ntuesday\n)",
            "#[derive(Default)]\nstruct day(int);\nconst monday: day = day(0);\nconst tuesday: day = day(1);",
        );
    }

    #[test]
    fn transform_var_decl_single_with_type() {
        assert_transformation(
            "package main;\nvar pi float64=3.1415",
            "static mut pi: float64 = 3.1415;",
        );
    }

    #[test]
    fn transform_public_var_decl_single_with_type() {
        assert_transformation(
            "package main;\nvar PI float64=3.1415",
            "pub static mut PI: float64 = 3.1415;",
        );
    }

    #[test]
    fn transform_var_decl_single_without_type() {
        assert_transformation(
            "package main;\nvar pi =3.1415",
            "static mut pi: float = 3.1415;",
        );
    }

    #[test]
    fn transform_public_var_decl_single_without_type() {
        assert_transformation(
            "package main;\nvar PI =3.1415",
            "pub static mut PI: float = 3.1415;",
        );
    }

    #[test]
    fn transform_var_decl_single_with_type_in_function() {
        assert_transformation(
            "package main;\nfunc test(){\nvar PI float64=3.1415\n}",
            "fn test(){\nlet mut PI: float64 = 3.1415;\n}",
        );
    }

    #[test]
    fn transform_var_decl_single_without_type_in_function() {
        assert_transformation(
            "package main;\nfunc test(){var PI =3.1415}",
            "fn test(){\nlet mut PI: float = 3.1415;\n}",
        );
    }

    #[test]
    fn transform_var_decl_single_without_value_in_function() {
        assert_transformation(
            "package main;\nfunc test(){\nvar PI float64\n}",
            "fn test(){\nlet mut PI: float64 = Default::default();\n}",
        );
    }

    #[test]
    fn transform_break() {
        assert_transformation(
            "package main;\nfunc test(){for {break}}",
            "fn test(){\nloop {\nbreak;\n}\n}",
        );
    }

    #[test]
    fn transform_break_with_label() {
        assert_transformation(
            "package main;\nfunc test(){for {break outter}}",
            "fn test(){\nloop {\nbreak 'outter;\n}\n}",
        );
    }

    #[test]
    fn transform_continue() {
        assert_transformation(
            "package main;\nfunc test(){for {continue}}",
            "fn test(){\nloop {\ncontinue;\n}\n}",
        );
    }

    #[test]
    fn transform_continue_with_label() {
        assert_transformation(
            "package main;\nfunc test(){for {continue outter}}",
            "fn test(){\nloop {\ncontinue 'outter;\n}\n}",
        );
    }

    #[test]
    fn transform_function_with_type_param() {
        assert_transformation(
            "package main;\nfunc test[t any](){}",
            "fn test<t: any>(){\n\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_no_tag_and_complex_cases_and_no_default() {
        assert_transformation(
            "package main;\nfunc test(){switch{case x==0:return 0;\ncase x==1: dothing()}}",
            "fn test(){\nif (x == 0) == true {\nreturn 0;\n} else if (x == 1) == true {\ndothing()\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_no_tag_and_complex_cases_and_default() {
        assert_transformation(
            "package main;\nfunc test(){switch{case x==0:return 0;\ncase x==1: dothing();default: dootherthing()}}",
            "fn test(){\nif (x == 0) == true {\nreturn 0;\n} else if (x == 1) == true {\ndothing()\n} else  {\ndootherthing()\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_tag_and_complex_cases_and_no_default() {
        assert_transformation(
            "package main;\nfunc test(){switch false {case x==0:return 0;\ncase x==1: dothing()}}",
            "fn test(){\nif (x == 0) == false {\nreturn 0;\n} else if (x == 1) == false {\ndothing()\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_tag_and_complex_cases_and_default() {
        assert_transformation(
            "package main;\nfunc test(){switch false{case x==0:return 0;\ncase x==1: dothing();default: dootherthing()}}",
            "fn test(){\nif (x == 0) == false {\nreturn 0;\n} else if (x == 1) == false {\ndothing()\n} else  {\ndootherthing()\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_no_tag_and_complex_multi_cases_and_no_default() {
        assert_transformation(
            "package main;\nfunc test(){switch{case x==0, x==2:return 0;\ncase x==1: dothing()}}",
            "fn test(){\nif (x == 0) == true || (x == 2) == true {\nreturn 0;\n} else if (x == 1) == true {\ndothing()\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_tag_and_simple_cases_and_no_default() {
        assert_transformation(
            "package main;\nfunc test(){switch number {case 0:return 0;\ncase one: dothing()}}",
            "fn test(){\nmatch number {\n0 => {\nreturn 0;\n}\none => {\ndothing()\n}\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_tag_and_simple_cases_and_default() {
        assert_transformation(
            "package main;\nfunc test(){switch number {case 0:return 0;\ncase one: dothing();default: dootherthing()}}",
            "fn test(){\nmatch number {\n0 => {\nreturn 0;\n}\none => {\ndothing()\n}\n_ => {\ndootherthing()\n}\n}\n}",
        );
    }

    #[test]
    fn transform_switch_stmt_with_tag_and_simple_multi_cases_and_no_default() {
        assert_transformation(
            "package main;\nfunc test(){switch number {case 0, 2:return 0;\ncase one, three: dothing()}}",
            "fn test(){\nmatch number {\n0 | 2 => {\nreturn 0;\n}\none | three => {\ndothing()\n}\n}\n}",
        );
    }

    #[test]
    fn transform_type_switch_stmt_with_no_decl_and_simple_cases() {
        assert_transformation(
            "package main;\nfunc test(){switch x.(type){case int:do_int_thing();\ncase float: do_float_thing()}}",
            "fn test(){\nmatch x {\nint => {\ndo_int_thing()\n}\nfloat => {\ndo_float_thing()\n}\n}\n}",
        );
    }

    #[test]
    fn transform_type_switch_stmt_with_decl_and_simple_cases() {
        assert_transformation(
            "package main;\nfunc test(){switch v:=x.(type){case int:do_int_thing(v);\ncase float: do_float_thing(v)}}",
            "fn test(){\nmatch x {\nint(v) => {\ndo_int_thing(v)\n}\nfloat(v) => {\ndo_float_thing(v)\n}\n}\n}",
        );
    }

    #[test]
    fn transform_slice_with_no_indices() {
        assert_transformation("package main;\nfunc test(){x[:]}", "fn test(){\nx[..]\n}");
    }

    #[test]
    fn transform_slice_with_both_indices() {
        assert_transformation(
            "package main;\nfunc test(){x[1:4]}",
            "fn test(){\nx[1..4]\n}",
        );
    }

    #[test]
    fn transform_slice_with_first_index() {
        assert_transformation("package main;\nfunc test(){x[1:]}", "fn test(){\nx[1..]\n}");
    }

    #[test]
    fn transform_slice_with_second_index() {
        assert_transformation("package main;\nfunc test(){x[:4]}", "fn test(){\nx[..4]\n}");
    }

    #[test]
    fn transform_declaration_type_pointer() {
        assert_transformation(
            "package main;\ntype test *int",
            "type test<'a> = &'a mut int;",
        );
    }

    #[test]
    fn transform_declaration_type_slice() {
        assert_transformation(
            "package main;\ntype test []int",
            "type test<'a> = &'a [int];",
        );
    }

    #[test]
    fn transform_interface_with_no_elements() {
        assert_transformation("package main;\ntype test interface {}", "trait test {\n\n}");
    }

    #[test]
    fn transform_interface_with_one_method() {
        assert_transformation(
            "package main;\ntype test interface {callme() string}",
            "trait test {\nfn callme()->string;\n}",
        );
    }

    #[test]
    fn transform_type_chan() {
        assert_transformation(
            "package main;\nfunc test () chan thing{}",
            "fn test()->chan<thing>{\n\n}",
        );
    }

    #[test]
    fn transform_type_decl_for_chan() {
        assert_transformation(
            "package main;\ntype myChan=chan thing",
            "type myChan = chan<thing>;",
        );
    }

    #[test]
    fn transform_type_decl_for_array() {
        assert_transformation("package main;\ntype arr=[3]int", "type arr = [int; 3];");
    }

    #[test]
    fn transform_type_decl_for_func() {
        assert_transformation(
            "package main;\ntype test=func(string)int",
            "type test = Box<dyn Fn(string)->int>;",
        );
    }

    #[test]
    fn transform_multiple_type_decls() {
        assert_transformation(
            "package main;\ntype test=int\ntype other=string",
            "type test = int;\ntype other = string;",
        );
    }

    #[test]
    fn transform_type_struct_decl_with_nested_anonymus_struct() {
        assert_transformation(
            "package main;\ntype test struct{first struct{}}",
            "#[derive(Default)]\npub struct AnonymousStruct1{\n\n}\n#[derive(Default)]\nstruct test{\npub first: AnonymousStruct1,\n}",
        );
    }

    #[test]
    fn transform_map_type_decl() {
        assert_transformation(
            "package main;\ntype test map[key]val",
            "type test = HashMap<key, val>;",
        );
    }

    #[test]
    fn transform_defer_statement() {
        assert_transformation(
            "package main;\nfunc test () {defer x();}",
            "fn test(){\nlet _defer = core::mem::DropGuard::new((), || x());\n}",
        );
    }

    #[test]
    fn transform_go_statement() {
        assert_transformation(
            "package main;\nfunc test () {go x();}",
            "fn test(){\nstd::thread::spawn(|| x())\n}",
        );
    }

    #[test]
    fn transform_inc_statement() {
        assert_transformation("package main;\nfunc test () {i++}", "fn test(){\ni += 1\n}");
    }

    #[test]
    fn transform_dec_statement() {
        assert_transformation("package main;\nfunc test () {i--}", "fn test(){\ni -= 1\n}");
    }

    #[test]
    fn transform_nested_struct_initialisation() {
        assert_transformation(
            "package main;\ntype inner struct{inner_key string}\ntype outter struct{outter_key inner}\nfunc test () {test:=outter{outter_key :{inner_key :\"hello\"}}}",
            "#[derive(Default)]\nstruct inner{\npub inner_key: string,\n}\n#[derive(Default)]\nstruct outter{\npub outter_key: inner,\n}\nfn test(){\nlet mut test = outter {\noutter_key: inner {\ninner_key: \"hello\".to_string(),\n},\n};\n}",
        );
    }

    #[test]
    fn transform_implicit_struct_initialisation_in_array_literal() {
        assert_transformation(
            "package main;\ntype inner struct{inner_key string}\nfunc test () {test:=[1]inner{{inner_key :\"hello\"}}}",
            "#[derive(Default)]\nstruct inner{\npub inner_key: string,\n}\nfn test(){\nlet mut test = {\nlet array: [inner; 1] = [inner {\ninner_key: \"hello\".to_string(),\n}];\narray\n};\n}",
        );
    }

    #[test]
    fn transforms_channel_recv_operation() {
        assert_transformation(
            "package test\nfunc test(){ res := <-channel}",
            "fn test(){\nlet mut res = channel.recv();\n}",
        )
    }

    #[test]
    fn transforms_channel_send_operation() {
        assert_transformation(
            "package test\nfunc test(){ channel<-msg}",
            "fn test(){\nchannel.send(msg)\n}",
        )
    }

    #[test]
    fn transforms_select_statement() {
        assert_transformation(
            "package test\nfunc test(){\nselect {\ncase res1 := <-chan1:\ndothing()\ncase res2 := <-chan2:\ndo_other_thing()\n}}",
            "fn test(){\nselect!{\nres1 = chan1.recv() => {\ndothing()\n}\nres2 = chan2.recv() => {\ndo_other_thing()\n}\n}\n}",
        )
    }

    #[test]
    fn transforms_nested_if_statements() {
        assert_transformation(
            "package test\nfunc test(){\nif true{if true{}\nif true{}}\n}",
            "fn test(){\nif true {\nif true {\n\n};\nif true {\n\n}\n}\n}",
        )
    }

    #[test]
    fn run_transformation() {
        //        panic!("{:?}", std::env::current_dir());
        let root = "src/transform/test-data";
        for dir in std::fs::read_dir(root).unwrap() {
            let dir = dir.unwrap();
            let mut parser = Parser::from_file(dir.path().join("input.go")).unwrap();
            let mut file = parser
                .parse_file()
                .inspect_err(|e| eprintln!("{e:?}"))
                .unwrap()
                .into();
            let scope = Rc::new(RefCell::new(Scope::new_universe()));
            find_idents_in_file(&file, &mut scope.borrow_mut());
            let hooks = pre::Hooks {
                types: vec![],
                func_types: vec![&return_slice_to_vec],
                statements: vec![&transform_switches_with_fallthrough_to_if],
                expressions: vec![&replace_make_with_default],
            };

            pre::apply_to_file(&mut file, &mut Context::new(scope.clone()), &hooks);
            let scope = Rc::new(RefCell::new(Scope::new_universe()));
            find_idents_in_file(&file, &mut scope.borrow_mut());
            infer_types_for_file(
                &file,
                &mut Context::new(scope.clone()).next_scope().unwrap(),
            );
            let got = convert_source(
                file,
                &mut Context::new(scope).next_scope().unwrap(),
                &mut Settings::default(),
            )
            .unwrap();
            let output_path = dir.path().join("output.rs");
            if let Ok(expected) = std::fs::read_to_string(&output_path) {
                assert_eq!(got, expected, "{}", dir.file_name().to_string_lossy());
            } else {
                std::fs::write(output_path, got).unwrap();
            }
        }
    }
}
