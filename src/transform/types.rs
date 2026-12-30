use crate::{
    ast::{
        ArrayType, Field, FuncType, Ident, InstantiatedType, InterfaceElem, InterfaceType, MapType,
        NameType, SliceType, StructType, Type, TypeElem, TypeTerm,
    },
    global_data::Settings,
    transform::{convert_function_signature, expressions::convert_expr},
    type_inference::{BasicType, Context, GoType, type_has_lifetime},
};

use super::transform_ident;

/// This is used to hold type declarations that cannot be inserted in place but that need to be inserted somewhere.
/// This is needed because Go allows for nameless structs and interfaces but rust does not so we must give them names and declare them separately then reference their names in place.
pub struct WithExtraTypeDecls {
    /// Represents the current code to be inserted in place
    pub typ: String,
    /// Represents code to be inserted not in the current position
    pub extras: Vec<String>,
}

impl WithExtraTypeDecls {
    /// This appends all of the current extras into the passed `Vec` and returns the inline name.
    /// This is typically used in contexts where multiple `WithExtraTypedecls` are being returned from functions and all of the extras must be collected into a single `Vec` to be returned later on.
    pub fn add_to(self, extras: &mut Vec<String>) -> String {
        extras.extend(self.extras);
        self.typ
    }

    pub fn single(typ: String) -> Self {
        Self {
            extras: vec![],
            typ,
        }
    }

    pub fn single_str(typ: &str) -> Self {
        Self {
            extras: vec![],
            typ: typ.to_string(),
        }
    }
}

/// Returns the rust representation of a type declaration for the specified type with the given name along with any anonymus types that were made while making the passed type.
pub fn convert_named_type(
    name: &Ident,
    typ: &Type,
    alias: bool,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let pub_decl = if name.as_str().chars().next().unwrap().is_uppercase() {
        "pub "
    } else {
        ""
    };
    let has_lifetime = type_has_lifetime(typ, context);
    let lifetime_decl = if has_lifetime { "<'a>" } else { "" };
    match typ {
        Type::Name(t_name) => {
            let typ = convert_name(t_name);
            if alias {
                let name = transform_ident(&name);
                WithExtraTypeDecls::single(format!("{pub_decl}type {name}{lifetime_decl} = {typ};"))
            } else {
                let name = transform_ident(&name);
                WithExtraTypeDecls::single(format!(
                    "#[derive(Default)]\n{pub_decl}struct {name}{lifetime_decl}({typ});"
                ))
            }
        }
        Type::Struct(struct_t) => convert_struct(
            name,
            struct_t,
            context,
            settings,
            pub_decl,
            false,
            has_lifetime,
        ),
        Type::Interface(interface_type) => {
            convert_interface(name, interface_type, context, settings, pub_decl, false)
        }
        other => {
            // There is nothing special about the remaining types so we can use normal rust type declaration syntax for them and not provide lifetime anotations.
            // TODO Investigate making these not just type aliases.
            let typ = convert_unnamed_type(other, context, settings, false, has_lifetime)
                .add_to(&mut extras);
            let name = transform_ident(name);
            let decl = format!("{pub_decl}type {name}{lifetime_decl} = {typ};");
            WithExtraTypeDecls { extras, typ: decl }
        }
    }
}

fn convert_interface(
    name: &Ident,
    interface_type: &InterfaceType,
    context: &mut Context,
    settings: &mut Settings,
    pub_decl: &str,
    infered: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let type_elements = interface_type
        .elements
        .iter()
        .filter_map(|el| match el {
            InterfaceElem::Type(el) => Some(el),
            _ => None,
        })
        .collect::<Vec<_>>();
    let requirements = match type_elements.as_slice() {
        [] => "".to_string(),
        other => {
            let reqs = other
                .iter()
                .map(|ty| {
                    ty.types
                        .iter()
                        .map(|ty| match ty {
                            TypeTerm::Type(ty) => {
                                convert_unnamed_type(ty, context, settings, infered, false)
                                    .add_to(&mut extras)
                            }
                            TypeTerm::UnderLyingType(under_lying_type) => {
                                let typ = convert_unnamed_type(
                                    &under_lying_type.typ,
                                    context,
                                    settings,
                                    infered,
                                    false,
                                )
                                .add_to(&mut extras);
                                format!("AsRef<{typ}>")
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" + ")
                })
                .collect::<Vec<_>>()
                .join(" + ");
            format!(": {reqs}")
        }
    };
    let methods = interface_type
        .elements
        .iter()
        .filter_map(|el| match el {
            InterfaceElem::Method(el) => Some(el),
            _ => None,
        })
        .map(|method| {
            convert_function_signature(
                &transform_ident(&method.name),
                &None,
                &method.typ,
                &mut context.next_scope().unwrap(),
                settings,
                infered,
            )
            .0 + ";"
        })
        .collect::<Vec<_>>()
        .join("\n");
    let name = transform_ident(name);
    let typ = format!("{pub_decl}trait {name}{requirements} {{\n{methods}\n}}");
    WithExtraTypeDecls { extras, typ }
}

pub fn convert_go_type(
    typ: GoType,
    context: &mut Context,
    settings: &mut Settings,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    match typ {
        GoType::Declared(typ) => {
            convert_unnamed_type(&typ, context, settings, true, include_lifetime)
        }
        GoType::Pointer(go_type) => {
            let WithExtraTypeDecls { typ, extras } =
                convert_go_type(*go_type, context, settings, include_lifetime);
            WithExtraTypeDecls {
                extras,
                typ: format!("*{typ}"),
            }
        }
        GoType::Basic(basic_type) => match basic_type {
            BasicType::Int => WithExtraTypeDecls::single_str("int"),
            BasicType::String => WithExtraTypeDecls::single_str("String"),
            BasicType::Float => WithExtraTypeDecls::single_str("float"),
            BasicType::Char => WithExtraTypeDecls::single_str("char"),
            BasicType::Bool => WithExtraTypeDecls::single_str("bool"),
            BasicType::Imag => WithExtraTypeDecls::single_str("imag"),
        },
        GoType::Function(func_type) => convert_func_type(&func_type, context, settings, true),
        GoType::Unknown | GoType::List(_) | GoType::Type(_) | GoType::TypeParam(_) => {
            WithExtraTypeDecls::single_str("_")
        }
    }
}

/// converts unnamed types to rust.
/// The infered parameter specifies if the type is in the source code or has been infered from the value being assigned.
/// This matters for scope traversal as we cannot call `Context::next_scope` when converting infered types as the scope was never created during scope resolution.
pub fn convert_unnamed_type(
    typ: &Type,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    // The surrounding type might need lifetime anotations somewhere in it, but possibly not here.
    // TODO, this is probably expensive and should be optimised.
    let include_lifetime = include_lifetime && type_has_lifetime(typ, context);
    match typ {
        Type::Name(name) => {
            if include_lifetime {
                let name = convert_name(name);
                WithExtraTypeDecls::single(format!("{name}<'a>"))
            } else {
                WithExtraTypeDecls::single(convert_name(name))
            }
        }
        Type::Instantiated(InstantiatedType { name, arguments }) => {
            // TODO figure out how to include lifetimes properly here
            let typ = convert_name(name);
            let arguments = arguments
                .iter()
                .map(|typ| {
                    convert_unnamed_type(typ, context, settings, infered, include_lifetime)
                        .add_to(&mut extras)
                })
                .collect::<Vec<_>>()
                .join(", ");
            let typ = format!("{typ}<{arguments}>");
            WithExtraTypeDecls { typ, extras }
        }
        Type::Struct(struct_t) => {
            let name = generate_type_name(AnonymousType::Struct(struct_t), settings);
            let struct_ = convert_struct(
                &name,
                struct_t,
                context,
                settings,
                "pub ",
                infered,
                include_lifetime,
            )
            .add_to(&mut extras);
            extras.push(struct_);
            let typ = transform_ident(&name);
            WithExtraTypeDecls { extras, typ }
        }
        Type::Slice(SliceType { typ }) => {
            let WithExtraTypeDecls { typ, extras } =
                convert_unnamed_type(typ, context, settings, infered, include_lifetime);
            let lifetime_decl = if include_lifetime { "'a " } else { "" };
            let typ = format!("&{lifetime_decl}[{typ}]");
            WithExtraTypeDecls { extras, typ }
        }
        Type::Array(ArrayType { len, typ, .. }) => {
            let mut extras = vec![];
            let len = convert_expr(len, &GoType::int(), context, settings).add_to(&mut extras);
            let typ = convert_unnamed_type(typ, context, settings, infered, include_lifetime)
                .add_to(&mut extras);
            let typ = format!("[{typ}; {len}]");
            WithExtraTypeDecls { extras, typ }
        }
        Type::Map(map_type) => {
            convert_map_type(map_type, context, settings, infered, include_lifetime)
        }
        Type::Pointer(pointer_type) => {
            let WithExtraTypeDecls { typ, extras } = convert_unnamed_type(
                &pointer_type.typ,
                context,
                settings,
                infered,
                include_lifetime,
            );
            let lifetime_decl = if include_lifetime { "'a " } else { "" };
            let typ = format!("&{lifetime_decl}mut {typ}");
            WithExtraTypeDecls { typ, extras }
        }
        Type::Paren(paren_type) => {
            let WithExtraTypeDecls { typ, extras } = convert_unnamed_type(
                &paren_type.typ,
                context,
                settings,
                infered,
                include_lifetime,
            );
            let typ = format!("({typ})");
            WithExtraTypeDecls { typ, extras }
        }
        Type::Function(func_type) => convert_func_type(func_type, context, settings, infered),
        Type::Channel(channel_type) => {
            let WithExtraTypeDecls { typ, extras } = convert_unnamed_type(
                &channel_type.typ,
                context,
                settings,
                infered,
                include_lifetime,
            );
            // Not strictly proper but good enough I think.
            let typ = format!("chan<{typ}>");
            WithExtraTypeDecls { typ, extras }
        }
        Type::Interface(interface_type) => {
            let name = generate_type_name(AnonymousType::Interface(interface_type), settings);
            let interface =
                convert_interface(&name, interface_type, context, settings, "pub ", infered)
                    .add_to(&mut extras);
            extras.push(interface);
            let name = transform_ident(&name);
            // TODO this needs to be done contextually
            let typ = format!("impl {name}");
            WithExtraTypeDecls { typ, extras }
        }
    }
}

pub fn convert_func_type(
    func_type: &FuncType,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
) -> WithExtraTypeDecls {
    let context = if !infered {
        &mut context.next_scope().unwrap()
    } else {
        context
    };

    let mut extras = vec![];

    let mut params = vec![];
    for param in &func_type.params {
        let typ =
            convert_unnamed_type(&param.typ, context, settings, infered, false).add_to(&mut extras);

        // Rust Fn types don't take name parameters so we only use the types here but we still must check each variant
        match param.identifiers.as_slice() {
            [] | [_] => {
                // We convert variadic parameters into vectors for now
                if param.variadic {
                    params.push(format!("Vec<{typ}>"));
                } else {
                    params.push(typ.clone());
                }
            }
            names => {
                for (index, _) in names.iter().enumerate() {
                    // We convert variadic parameters into vectors for now
                    if param.variadic && index == names.len() - 1 {
                        params.push(format!("Vec<{typ}>"));
                    } else {
                        params.push(typ.clone());
                    }
                }
            }
        };
    }
    let params = params.join(", ");

    let mut result = vec![];

    for res in &func_type.result {
        let typ =
            convert_unnamed_type(&res.typ, context, settings, infered, false).add_to(&mut extras);
        // unnamed
        if res.identifiers.is_empty() {
            result.push(typ.clone());
        } else {
            for _name in &res.identifiers {
                result.push(typ.clone());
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

    let typ = format!("Box<dyn Fn({params}){result}>");
    WithExtraTypeDecls { typ, extras }
}

fn convert_map_type(
    map_type: &MapType,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    let MapType { key, val, .. } = map_type;
    let mut extras = vec![];
    let key =
        convert_unnamed_type(key, context, settings, infered, include_lifetime).add_to(&mut extras);
    let val =
        convert_unnamed_type(val, context, settings, infered, include_lifetime).add_to(&mut extras);
    let typ = format!("HashMap<{key}, {val}>");
    WithExtraTypeDecls { extras, typ }
}

pub fn convert_name(name: &NameType) -> String {
    match name {
        NameType::Ident(ident) => ident.name.clone(),
        NameType::Qualified(qual_ident) => {
            format!(
                "{}::{}",
                transform_ident(&qual_ident.package),
                transform_ident(&qual_ident.identifier)
            )
        }
    }
}

// This just exists to ensure we generate the correct names for the correct types, the internal fields are not used at all.
pub enum AnonymousType<'a> {
    #[allow(dead_code)]
    Struct(&'a StructType),
    #[allow(dead_code)]
    Interface(&'a InterfaceType),
}

// TODO make this return an `Ident`
pub fn generate_type_name(typ: AnonymousType, settings: &mut Settings) -> Ident {
    let count = next_anon_count(settings);
    let name = match typ {
        AnonymousType::Struct(_) => format!("AnonymousStruct{count}"),
        AnonymousType::Interface(_) => format!("AnonymousInterface{count}"),
    };
    Ident { name }
}

fn next_anon_count(settings: &mut Settings) -> usize {
    settings.anonymous_name_counter += 1;
    settings.anonymous_name_counter
}

pub fn convert_struct(
    name: &Ident,
    typ: &StructType,
    context: &mut Context,
    settings: &mut Settings,
    pub_decl: &str,
    infered: bool,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let lifetime_decl = if include_lifetime { "<'a>" } else { "" };
    let derives = "#[derive(Default)]";
    let name = transform_ident(name);
    let header = format!("{pub_decl}struct {name}{lifetime_decl}");
    let mut fields = vec![];
    for field in &typ.fields {
        match &field.field {
            Field::Named(field) => {
                let typ =
                    convert_unnamed_type(&field.typ, context, settings, infered, include_lifetime)
                        .add_to(&mut extras);
                for name in &field.name {
                    let name = transform_ident(name);
                    fields.push(format!("pub {name}: {typ},",));
                }
            }
            Field::Embedded(field) => {
                let mut arguments = vec![];

                for arg in &field.type_args {
                    let typ =
                        convert_unnamed_type(arg, context, settings, infered, include_lifetime)
                            .add_to(&mut extras);
                    arguments.push(typ);
                }
                let arguments = if !arguments.is_empty() {
                    format!("<{}>", arguments.join(", "))
                } else {
                    String::new()
                };

                let name = match &field.typ {
                    NameType::Ident(name) => transform_ident(name),
                    NameType::Qualified(name) => transform_ident(&name.identifier),
                };

                let typ = convert_name(&field.typ);

                fields.push(format!("pub {name}: {typ}{arguments},"));
            }
        };
    }
    let fields = fields.join("\n");
    let typ = format!("{derives}\n{header}{{\n{fields}\n}}");
    WithExtraTypeDecls { extras, typ }
}

pub fn convert_type_element(
    constraint: &TypeElem,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
) -> WithExtraTypeDecls {
    match constraint.types.as_slice() {
        [constraint] => match constraint {
            TypeTerm::Type(typ) => convert_unnamed_type(typ, context, settings, infered, false),
            // TODO Maybe implement these as `AsRef<Type>`??
            other => unimplemented![
                "Underlying type constraints are not currently supported, got: {other:?}"
            ],
        },
        other => unimplemented![
            "Generic type constraints with more then 1 union type are not supported, got: {other:?}",
        ],
    }
}
