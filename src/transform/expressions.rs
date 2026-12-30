use gosyn::token::{LitKind, Operator};
use regex::regex;

use crate::{
    ast::{
        ArrayType, Call, CompositeLit, Element, Expression, Field, FuncLit, Ident, Index,
        KeyedElement, LiteralValue, MapType, NameType, Selector, Slice, SliceType, Type,
    },
    global_data::Settings,
    transform::{
        context::TransformContext,
        statements::convert_block_stmt,
        types::{WithExtraTypeDecls, convert_unnamed_type},
    },
    type_inference::{
        Context, GoType, ScopeKind, infer_type_for_expression, resolve_struct_fields_for_go_type,
        resolve_to_base_type, resolve_type_instantiation, type_has_lifetime,
    },
};

use super::{
    transform_ident,
    types::{AnonymousType, convert_name, convert_struct, generate_type_name},
};

pub fn convert_expr(
    expr: &Expression,
    expected_type: &GoType,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    match expr {
        Expression::Ident(ident) => WithExtraTypeDecls::single(transform_ident(ident)),
        Expression::Operation(op) => {
            let mut extras = vec![];
            let x = convert_expr(&op.x, &GoType::Unknown, context, settings).add_to(&mut extras);
            let y = op
                .y
                .as_ref()
                .map(|y| convert_expr(y, &GoType::Unknown, context, settings).add_to(&mut extras));
            let operator: &str = match op.op {
                Operator::AndNot => "&!",
                Operator::Xor if y.is_none() => "!",
                op => op.into(),
            };
            let operation = match y {
                Some(y) => {
                    let (left_type, left_context) = infer_type_for_expression(&op.x, context);
                    let left_type = resolve_to_base_type(left_type, left_context).0;
                    let (right_type, right_context) =
                        infer_type_for_expression(op.y.as_ref().unwrap(), context);
                    let right_type = resolve_to_base_type(right_type, right_context).0;
                    if left_type.is_string() && right_type.is_string() {
                        format!("{x} {operator} &{y}")
                    } else if left_type.is_char() && right_type.is_char() {
                        // Most operations that can be done on chars in go cannot be performed in rust so we just cast both values to u32, I'm sure this caan't go wrong
                        // We must wrap the first expression in brackets otherwise rust attempts to interpret the `<` as the start of generic parameters to `u32`.
                        format!("({x} as u32) {operator} {y} as u32")
                    } else if left_type == right_type {
                        format!("{x} {operator} {y}")
                    } else if left_type.is_int() && right_type.is_char() {
                        format!("({x} as u32) {operator} {y} as u32")
                    } else if left_type.is_char() && right_type.is_int() {
                        format!("({x} as u32) {operator} {y} as u32")
                    } else {
                        format!("{x} {operator} {y}")
                    }
                }
                None => {
                    // We need to handle channel operations
                    if operator == "<-" {
                        format!("{x}.recv()")
                    } else if operator == "&" {
                        format!("&mut {x}")
                    } else if operator == "+" {
                        // Rust does not support the unary + operator so we just return the expression without it
                        x
                    } else {
                        format!("{operator}{x}")
                    }
                }
            };
            WithExtraTypeDecls {
                extras,
                typ: operation,
            }
        }
        Expression::BasicLit(lit) => WithExtraTypeDecls::single(match lit.kind {
            LitKind::Ident => transform_ident(&Ident::from(lit.value.clone())),
            // We do this check because we don't want to allocate in rust const contests and we don't generally recieve a known expected type in that case.
            // TODO that is very silly, we should just pass around another context object or something that says if we're in a const declaration or not.
            // TODO This is the wrong context
            LitKind::String => transform_string_literal(
                &lit.value,
                resolve_to_base_type(expected_type.clone(), context.clone())
                    .0
                    .is_string(),
            ),
            LitKind::Char => {
                let lit = &lit.value;
                let unicode_escape_regex = regex!["\\\\u(?<e>[0-9a-fA-F]{4})"];
                let lit = unicode_escape_regex.replace_all(lit, "\\u{$e}");
                // Go performs this conversion implicitly but rust raises an error instead, to stay consistant with rust we perform this conversion but give a warning.
                let hex_escape_regex = regex!["\\\\x(([8-9a-fA-F][0-9a-fA-F])|(7[7-9a-fA-F]))"];
                // TODO see if we can skip this match and get a bool from the replace function in future so we don't duplicate work.
                if hex_escape_regex.is_match(&lit) {
                    eprintln!(
                        "Warning: converting invalid hex escapes to the unicode replacement character."
                    )
                }
                let lit = hex_escape_regex.replace_all(&lit, "\\u{fffd}");

                let lit = lit.replace("\\v", "\\x0B");
                let lit = lit.replace("\\a", "\\x07");
                let lit = lit.replace("\\b", "\\x08");
                let lit = lit.replace("\\f", "\\x0C");
                lit
            }
            _ => lit.value.clone(),
        }),
        Expression::Paren(expr) => {
            let WithExtraTypeDecls { typ: expr, extras } =
                convert_expr(&expr.expr, expected_type, context, settings);
            let expr = format!("({expr})");
            WithExtraTypeDecls { extras, typ: expr }
        }
        Expression::Call(call) => convert_call(call, context, settings),
        Expression::FuncLit(func) => convert_function_literal(func, context, settings),
        Expression::Selector(selector) => convert_selector(selector, context, settings),
        Expression::Index(index) => convert_index_expr(index, context, settings),
        // TODO Use the expected type information here
        Expression::CompositeLit(lit) => convert_composite_literal(lit, context, settings, false),
        Expression::Star(pointer) => {
            let expected_type = GoType::Pointer(Box::new(expected_type.clone()));
            let WithExtraTypeDecls { typ: expr, extras } =
                convert_expr(&pointer.right, &expected_type, context, settings);
            let expr = format!("*{expr}");
            WithExtraTypeDecls { extras, typ: expr }
        }
        Expression::Slice(slice) => convert_slice(slice, expected_type, context, settings),
        // TODO Handle variadics properly.
        // We just pass the variable for now as if it wasn't attemting to be flattened.
        // This works most of the time as it is generally used to pass to variadic functions where we also remove the rest parameter from so we end up just passing a vec to a vec in most cases hopefully.
        Expression::Ellipsis(ellipsis) => {
            if let Some(elt) = ellipsis.elt.as_deref() {
                convert_expr(elt, expected_type, context, settings)
            } else {
                WithExtraTypeDecls::single_str("_")
            }
        }
        Expression::TypeAssert(type_assertion) => {
            let mut extras = vec![];
            let exp = convert_expr(&type_assertion.left, &GoType::Unknown, context, settings)
                .add_to(&mut extras);
            let typ = convert_unnamed_type(&type_assertion.right, context, settings, false, false)
                .add_to(&mut extras);
            let type_assertion = format!("{exp}.as_type::<{typ}>()");
            WithExtraTypeDecls {
                extras,
                typ: type_assertion,
            }
        }
        Expression::Type(typ) => convert_unnamed_type(typ, context, settings, false, false),
    }
}

pub fn convert_call(
    call: &Call,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    // TODO Handle passing variadic arguments.
    // TODO Handle passing rest arguments.
    // TODO Handle passing type arguments.
    // TODO handle builtins

    let mut extras = vec![];
    // We attempt to catch type conversions here and replace them with the standard rust equivalent.
    let func = if let Expression::Ident(name) = call.func.as_ref()
        && context.get_variable_or(name.as_str()).is_none()
        && context.get_type(name.as_str()).is_some()
    {
        let name = transform_ident(name);
        format!("{name}::from")
    } else {
        convert_expr(&call.func, &GoType::Unknown, context, settings).add_to(&mut extras)
    };

    let (func_type, func_context) = infer_type_for_expression(&call.func, context);
    let func_type = resolve_to_base_type(func_type, func_context).0;
    let (expected_param_types, is_variadic) = match func_type {
        GoType::Function(func_type) | GoType::Declared(Type::Function(func_type)) => (
            func_type
                .params
                .iter()
                .flat_map(|param| match param.identifiers.len() {
                    0 => vec![&param.typ],
                    len => vec![&param.typ; len],
                })
                .map(|typ| GoType::Declared(typ.clone()))
                .collect(),
            func_type.params.last().is_some_and(|p| p.variadic),
        ),
        _ => (vec![], false),
    };
    let mut args = vec![];
    let mut variadic_args = vec![];
    let mut maybe_variadic_passthrough = false;
    for (i, expr) in call.args.iter().enumerate() {
        if is_variadic && i >= expected_param_types.len() - 1 {
            if call.dots && i == call.args.len() - 1 {
                maybe_variadic_passthrough = true
            }
            let expected_type = expected_param_types.last().unwrap_or(&GoType::Unknown);
            variadic_args
                .push(convert_expr(expr, expected_type, context, settings).add_to(&mut extras))
        } else {
            let expected_type = expected_param_types.get(i).unwrap_or(&GoType::Unknown);
            args.push(convert_expr(expr, expected_type, context, settings).add_to(&mut extras))
        }
    }
    if !variadic_args.is_empty() {
        if maybe_variadic_passthrough {
            // This index is safe because for this branch to be reach we must have put one and only one argument into this.
            let arg = &variadic_args[0];
            args.push(format!("{arg}.to_vec()"))
        } else {
            let variadic_args = variadic_args.join(", ");
            args.push(format!("vec![{variadic_args}]"));
        }
    };
    let args = args.join(", ");
    let call = format!("{func}({args})");
    WithExtraTypeDecls { extras, typ: call }
}

fn convert_function_literal(
    func: &FuncLit,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::FunctionLit);
    let mut extras = vec![];
    let mut params = vec![];
    for param in &func.typ.params {
        let typ =
            convert_unnamed_type(&param.typ, context, settings, false, false).add_to(&mut extras);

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

    let params = params.join(", ");

    let mut result = vec![];

    for res in &func.typ.result {
        let typ =
            convert_unnamed_type(&res.typ, context, settings, false, false).add_to(&mut extras);
        // unnamed
        if res.identifiers.is_empty() {
            result.push(typ.clone());
        } else {
            // TODO Insert initialisation code for result variable declarations into the function body like we do for proper function declarations.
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
    let statements = convert_block_stmt(&func.body, context, settings, &transform_context);
    // Note that `convert_block_stmt` wraps the block in braces so we don't need to wrap the body of the function in braces here
    let funtion = format!("|{params}|{result}{statements}");
    WithExtraTypeDecls {
        extras,
        typ: funtion,
    }
}

fn convert_composite_literal(
    lit: &CompositeLit,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
) -> WithExtraTypeDecls {
    let include_lifetime = lit
        .typ
        .as_ref()
        .is_some_and(|typ| type_has_lifetime(typ, context));

    let lifetime_decl = if include_lifetime { "<'a>" } else { "" };
    match &lit.typ {
        None => convert_lit_value(&lit.val, context, settings),
        Some(typ) => match typ {
            Type::Name(name) => {
                // TODO Fix this
                let name = Ident {
                    name: convert_name(name),
                };
                convert_struct_literal(&name, &lit.val, context, settings, infered)
            }
            Type::Instantiated(instantiated) => {
                match resolve_type_instantiation(instantiated.clone(), context.clone()).0 {
                    GoType::Declared(typ) => convert_composite_literal(
                        &CompositeLit {
                            typ: Some(typ),
                            val: lit.val.clone(),
                        },
                        context,
                        settings,
                        true,
                    ),
                    _ => {
                        // TODO fix this
                        let name = Ident {
                            name: convert_name(&instantiated.name),
                        };
                        convert_struct_literal(&name, &lit.val, context, settings, infered)
                    }
                }
            }
            Type::Map(map) => {
                convert_map_literal(map, &lit.val, context, settings, infered, include_lifetime)
            }
            Type::Array(arr) => {
                convert_array_literal(arr, &lit.val, context, settings, infered, include_lifetime)
            }
            Type::Slice(slice) => convert_slice_literal(
                slice,
                &lit.val,
                context,
                settings,
                infered,
                // TODO check if theres a better way to do this, currently it's guaranteed to be true because this is a slice even if the elements don't need lifetimes
                include_lifetime,
            ),
            Type::Struct(struct_type) => {
                let name = generate_type_name(AnonymousType::Struct(struct_type), settings);
                let mut extras = convert_struct(
                    &name,
                    struct_type,
                    context,
                    settings,
                    "pub ",
                    infered,
                    include_lifetime,
                );
                let struct_literal =
                    convert_struct_literal(&name, &lit.val, context, settings, infered)
                        .add_to(&mut extras);
                WithExtraTypeDecls {
                    extras,
                    typ: struct_literal,
                }
            }
            other => unimplemented![
                "Not all composite literals can be transformed yet, failed to convert {other:?}"
            ],
        },
    }
}

fn convert_struct_literal(
    name: &Ident,
    values: &LiteralValue,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let struct_type = context.get_type_or_unknown(name.as_str());
    let field_types = resolve_struct_fields_for_go_type(struct_type.0, &struct_type.1);
    let mut fields = vec![];
    // If we can't determine names for fields then we will call `::new` on the struct instead passing the given fields as arguments, we should be able to determine the correct names in most cases.
    let mut unnamed_fields = false;
    let mut output_macro = false;
    for (i, KeyedElement { key, val }) in values.values.iter().enumerate() {
        let (key, expected_type) = match key {
            Some(Element::Expr(Expression::Ident(ident))) => {
                let key = transform_ident(ident);
                let mut expected_type = GoType::Unknown;
                for decl in &field_types.0 {
                    match &decl.field {
                        Field::Named(field) => {
                            for name in &field.name {
                                if name == ident {
                                    expected_type = GoType::Declared(field.typ.clone());
                                    break;
                                }
                            }
                        }
                        Field::Embedded(field) => match &field.typ {
                            NameType::Ident(name) => {
                                if name == ident {
                                    expected_type = GoType::Declared(Type::Name(NameType::Ident(
                                        ident.clone(),
                                    )));
                                    if field.pointer {
                                        expected_type = GoType::Pointer(Box::new(expected_type));
                                        break;
                                    }
                                }
                            }
                            // TODO Infer types outside this package
                            _ => {}
                        },
                    }
                }
                (Some(key), expected_type)
            }
            // We output a macro instead and give a warning
            Some(key) => {
                eprintln!(
                    "Warning: Found non identifier key for struct {}, outputting it as a macro",
                    name.as_str()
                );
                output_macro = true;
                (
                    Some(convert_element(key, context, settings).add_to(&mut extras)),
                    GoType::Unknown,
                )
            }
            _ => {
                let mut expected_type = GoType::Unknown;
                let mut i = i;
                for decl in &field_types.0 {
                    match &decl.field {
                        Field::Named(field) => {
                            if i < field.name.len() {
                                expected_type = GoType::Declared(field.typ.clone());
                                break;
                            } else {
                                i -= field.name.len();
                            };
                        }
                        Field::Embedded(field) => {
                            if i == 0 {
                                expected_type = GoType::Type(Type::Name(field.typ.clone()));
                                if field.pointer {
                                    expected_type = GoType::Pointer(Box::new(expected_type))
                                }
                                break;
                            } else {
                                i -= 1;
                            }
                        }
                    }
                }
                (None, expected_type)
            }
        };
        let val = match val {
            Element::Expr(expr) => {
                convert_expr(expr, &expected_type, context, settings).add_to(&mut extras)
            }
            Element::LitValue(lit_value) => match expected_type {
                GoType::Declared(typ) => convert_composite_literal(
                    &CompositeLit {
                        typ: Some(typ),
                        val: lit_value.clone(),
                    },
                    context,
                    settings,
                    infered,
                )
                .add_to(&mut extras),
                // TODO Check more cases here, particularly pointers
                _ => convert_lit_value(lit_value, context, settings).add_to(&mut extras),
            },
        };
        if key.is_none() {
            unnamed_fields = true;
        }
        fields.push((key, val))
    }
    let name = if output_macro {
        format!("{}!", name.as_str())
    } else {
        name.as_str().to_string()
    };
    let mut expected_field_count = 0;
    for decl in &field_types.0 {
        match &decl.field {
            Field::Named(field) => expected_field_count += field.name.len(),
            Field::Embedded(_) => expected_field_count += 1,
        }
    }
    // If we can't determine names then call `::new` as a fallback so we can at least output something.
    if unnamed_fields && !field_types.0.is_empty() {
        let mut named_fields = vec![];
        'outter: for decl in &field_types.0 {
            match &decl.field {
                Field::Named(field) => {
                    for name in &field.name {
                        let Some((_, value)) = fields.try_remove(0) else {
                            break 'outter;
                        };
                        named_fields.push((Some(transform_ident(name)), value));
                    }
                }
                Field::Embedded(field) => {
                    let Some((_, value)) = fields.try_remove(0) else {
                        break 'outter;
                    };
                    let name = match &field.typ {
                        NameType::Ident(ident) => ident,
                        NameType::Qualified(name) => &name.identifier,
                    };
                    named_fields.push((Some(transform_ident(name)), value));
                }
            }
        }
        if !fields.is_empty() {
            eprintln!(
                "Warning: Attempted to create struct with too many unnamed fields, adding the extras with `_` for the field name."
            );
            for (_, field) in fields {
                named_fields.push((Some("_".to_string()), field));
            }
        }
        unnamed_fields = false;
        fields = named_fields;
    }

    let struct_literal = if unnamed_fields {
        let fields = fields
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
            .join(", ");

        format!("{name}::new({fields})")
    } else {
        let default_fields = if fields.len() < expected_field_count {
            "\n..Default::default()"
        } else {
            ""
        };
        let fields = fields
            .into_iter()
            .map(|(key, value)| format!("{}: {},", key.unwrap(), value))
            .collect::<Vec<_>>()
            .join("\n");
        format!("{name} {{\n{fields}{default_fields}\n}}")
    };

    WithExtraTypeDecls {
        extras,
        typ: struct_literal,
    }
}

fn convert_map_literal(
    map: &MapType,
    val: &LiteralValue,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let key_type = convert_unnamed_type(&map.key, context, settings, infered, include_lifetime)
        .add_to(&mut extras);
    let val_type = convert_unnamed_type(&map.val, context, settings, infered, include_lifetime)
        .add_to(&mut extras);
    let expected_key_type =
        resolve_to_base_type(GoType::Declared(*map.key.clone()), context.clone()).0;
    let expected_val_type =
        resolve_to_base_type(GoType::Declared(*map.val.clone()), context.clone()).0;
    let mut contents = vec![];
    for KeyedElement { key, val } in &val.values {
        let key = key.as_ref().expect("unkeyed map found");
        let key = match key {
            Element::Expr(expr) => {
                convert_expr(expr, &expected_key_type, context, settings).add_to(&mut extras)
            }
            Element::LitValue(lit_value) => convert_composite_literal(
                &CompositeLit {
                    typ: Some(*map.key.clone()),
                    val: lit_value.clone(),
                },
                context,
                settings,
                infered,
            )
            .add_to(&mut extras),
        };
        let val = match val {
            Element::Expr(expr) => {
                convert_expr(expr, &expected_val_type, context, settings).add_to(&mut extras)
            }
            Element::LitValue(lit_value) => convert_composite_literal(
                &CompositeLit {
                    typ: Some(*map.val.clone()),
                    val: lit_value.clone(),
                },
                context,
                settings,
                infered,
            )
            .add_to(&mut extras),
        };
        contents.push((key, val));
    }
    let contents = contents
        .into_iter()
        .map(|(key, value)| format!("map.insert({key}, {value});"))
        .collect::<Vec<_>>()
        .join("\n");
    let map =
        format!("{{\nlet mut map = HashMap::<{key_type}, {val_type}>::new();\n{contents}\nmap\n}}");

    WithExtraTypeDecls { extras, typ: map }
}

fn convert_array_literal(
    arr: &ArrayType,
    val: &LiteralValue,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let el_type = convert_unnamed_type(&arr.typ, context, settings, infered, include_lifetime)
        .add_to(&mut extras);
    if let Type::Struct(_) = &*arr.typ {
        context
            .scope
            .borrow_mut()
            .add_type(el_type.clone(), GoType::Declared(*arr.typ.clone()));
    }
    let expected_type = Type::Name(NameType::Ident(Ident {
        name: el_type.clone(),
    }));
    let expected_go_type =
        resolve_to_base_type(GoType::Declared(expected_type.clone()), context.clone()).0;
    let len = convert_expr(&arr.len, &GoType::int(), context, settings).add_to(&mut extras);
    let mut elements = vec![];
    let mut keyed_elements = vec![];
    for KeyedElement { key, val } in &val.values {
        let key = key.as_ref().map(|key| match key {
            Element::Expr(expr) => {
                convert_expr(expr, &GoType::int(), context, settings).add_to(&mut extras)
            }
            _ => {
                unreachable!("key for arrays must be integer expressions")
            }
        });

        let val = match val {
            Element::Expr(expr) => {
                convert_expr(expr, &expected_go_type, context, settings).add_to(&mut extras)
            }
            Element::LitValue(lit_value) => convert_composite_literal(
                &CompositeLit {
                    typ: Some(Type::Name(NameType::Ident(Ident {
                        name: el_type.clone(),
                    }))),
                    val: lit_value.clone(),
                },
                context,
                settings,
                infered,
            )
            .add_to(&mut extras),
        };
        if let Some(key) = key {
            keyed_elements.push((key, val));
        } else if let Some((key, _)) = keyed_elements.last().cloned() {
            keyed_elements.push((format!("{key} + 1"), val));
        } else {
            elements.push(val);
        }
    }
    let elements = if keyed_elements.is_empty() {
        elements.join(", ")
    } else {
        format!("Default::default(); {len}")
    };
    let keyed_elements = keyed_elements
        .into_iter()
        .map(|(key, val)| format!("array[{key} as usize] = {val};"))
        .collect::<Vec<_>>()
        .join("\n");
    let arr = if keyed_elements.is_empty() {
        format!("{{\nlet array: [{el_type}; {len}] = [{elements}];\narray\n}}")
    } else {
        format!("{{\nlet array: [{el_type}; {len}] = [{elements}];\n{keyed_elements}\narray\n}}")
    };

    WithExtraTypeDecls { extras, typ: arr }
}

fn convert_slice_literal(
    slice: &SliceType,
    val: &LiteralValue,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
    include_lifetime: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let el_type =
        convert_unnamed_type(&slice.typ, context, settings, infered, false).add_to(&mut extras);
    if let Type::Struct(_) = &*slice.typ {
        context
            .scope
            .borrow_mut()
            .add_type(el_type.clone(), GoType::Declared(*slice.typ.clone()));
    }
    let expected_type = Type::Name(NameType::Ident(Ident {
        name: el_type.clone(),
    }));
    let expected_go_type = GoType::Declared(expected_type.clone());
    let mut elements = vec![];
    for KeyedElement { key, val } in &val.values {
        if key.is_some() {
            unimplemented!("keyed slice literals are not supported")
        }

        let val = match val {
            Element::Expr(expr) => {
                convert_expr(expr, &expected_go_type, context, settings).add_to(&mut extras)
            }
            Element::LitValue(lit_value) => convert_composite_literal(
                &CompositeLit {
                    typ: Some(expected_type.clone()),
                    val: lit_value.clone(),
                },
                context,
                settings,
                true,
            )
            .add_to(&mut extras),
        };
        elements.push(val);
    }
    let elements = elements.join(", ");
    // TODO Perform analysis here to determine if we should make a `Vec` instead.
    let slice = format!("&[{elements}]");
    WithExtraTypeDecls { extras, typ: slice }
}

fn convert_element(
    element: &Element,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    match element {
        Element::Expr(expr) => convert_expr(expr, &GoType::Unknown, context, settings),
        Element::LitValue(lit_value) => convert_lit_value(lit_value, context, settings),
    }
}

fn convert_lit_value(
    lit_value: &LiteralValue,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let mut elements = vec![];
    let mut keyed = false;
    for KeyedElement { key, val } in &lit_value.values {
        let key = if let Some(key) = key {
            keyed = true;
            let key = convert_element(key, context, settings).add_to(&mut extras);
            format!("{key}: ")
        } else {
            String::new()
        };
        let element = convert_element(val, context, settings).add_to(&mut extras);
        elements.push(format!("{key}{element}"));
    }
    let elements = if keyed {
        elements.join(",\n")
    } else {
        elements.join(", ")
    };

    let val = if keyed {
        format!("hash_map!{{\n{elements}\n}}")
    } else {
        format!("vec![{elements}]")
    };

    WithExtraTypeDecls { extras, typ: val }
}

fn convert_selector(
    selector: &Selector,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let WithExtraTypeDecls { typ: left, extras } =
        convert_expr(&selector.x, &GoType::Unknown, context, settings);
    let right = transform_ident(&selector.sel);
    let selector = format!("{left}.{right}");
    WithExtraTypeDecls {
        extras,
        typ: selector,
    }
}

fn convert_index_expr(
    index: &Index,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    // TODO, Do type inference here to attempt to work out if this should be a type instantiation.

    let mut extras = vec![];
    let left = convert_expr(&index.left, &GoType::Unknown, context, settings).add_to(&mut extras);
    let (left_type, left_context) = infer_type_for_expression(&index.left, context);
    let left_type = resolve_to_base_type(left_type, left_context).0;
    let index_expr =
        convert_expr(&index.index, &GoType::Unknown, context, settings).add_to(&mut extras);
    let index_expr = match &*index.index {
        Expression::Operation(_) => format!("({index_expr}) as usize"),
        Expression::BasicLit(lit) if lit.kind == LitKind::Integer => index_expr,
        Expression::BasicLit(lit) if lit.kind == LitKind::Integer => {
            // `char` does not implement `From` for any other integer types it seems so we must do this ourselves.
            format!("{index_expr} as u32 as usize")
        }
        _ => format!("{index_expr} as usize"),
    };
    let index = if left_type.is_string() {
        format!("{left}.chars().nth({index_expr}).unwrap()")
    } else {
        format!("{left}[{index_expr}]")
    };
    WithExtraTypeDecls { extras, typ: index }
}

fn convert_slice(
    slice: &Slice,
    expected_type: &GoType,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let left = convert_expr(&slice.left, &GoType::Unknown, context, settings).add_to(&mut extras);
    let (left_type, left_context) = infer_type_for_expression(&slice.left, context);
    let left_type = resolve_to_base_type(left_type, left_context).0;
    let index = slice.index.each_ref().map(|index| {
        index.as_deref().map(|exp| {
            let index = convert_expr(exp, &GoType::int(), context, settings).add_to(&mut extras);
            // TODO perform more analysis here to determine when we don't need to do the cast as it is ugly to have everywhere.
            // This will require fleshing out the types and functions in the standard library properly.
            match exp {
                Expression::Operation(_) => format!("({index}) as usize"),
                Expression::BasicLit(lit) if lit.kind == LitKind::Integer => index,
                Expression::BasicLit(lit) if lit.kind == LitKind::Integer => {
                    // `char` does not implement `From` for any other integer types it seems so we must do this ourselves.
                    format!("{index} as u32 as usize")
                }
                _ => format!("{index} as usize"),
            }
        })
    });

    let index = match index {
        [None, None, None] => "..".to_string(),
        [Some(start), None, None] => format!("{start}.."),
        [None, Some(end), None] => format!("..{end}"),
        [Some(start), Some(end), None] => format!("{start}..{end}"),
        [start, end, Some(_cap)] => {
            // TODO make this work with cloning and stuff
            eprintln!(
                "Warning: full slice expressions have no direct equivalent in rust, just outputting a normal slice expression"
            );
            match [start, end] {
                [None, None] => "..".to_string(),
                [Some(start), None] => format!("{start}.."),
                [None, Some(end)] => format!("..{end}"),
                [Some(start), Some(end)] => format!("{start}..{end}"),
            }
        }
    };

    let mut index = format!("{left}[{index}]");
    let expected_type = resolve_to_base_type(expected_type.clone(), context.clone()).0;
    if expected_type.is_string() {
        index = format!("{index}.to_string()")
    }
    WithExtraTypeDecls { extras, typ: index }
}

pub fn transform_string_literal(lit: &str, allocate: bool) -> String {
    // We don't escape things in raw strings
    let lit = if lit.starts_with('`') {
        format!("r#\"{}\"#", &lit[1..(lit.len() - 1)])
    } else {
        let unicode_4hex_escape_regex = regex!["\\\\u(?<e>[0-9a-fA-F]{4})"];
        let lit = unicode_4hex_escape_regex.replace_all(&lit, "\\u{$e}");
        let unicode_8hex_escape_regex = regex!["\\\\U(?<f>[0-9a-fA-F]{4})(?<s>[0-9a-fA-F]{4})"];
        // TODO Check this is how this should be handled, I doubt it is but not sure what else to do.
        // It might be worth converting all go strings to be byte strings maybe as rust doesn't actually allow non utf8 characters in strings but go does.
        let lit = unicode_8hex_escape_regex.replace_all(&lit, "\\u{$f}\\u{$s}");
        // Go performs this conversion implicitly but rust raises an error instead, to stay consistant with rust we perform this conversion but give a warning.
        let hex_escape_regex = regex!["\\\\x(([8-9a-fA-F][0-9a-fA-F])|(7[7-9a-fA-F]))"];
        // TODO see if we can skip this match and get a bool from the replace function in future so we don't duplicate work.
        if hex_escape_regex.is_match(&lit) {
            eprintln!(
                "Warning: converting invalid hex escapes to the unicode replacement character."
            )
        }
        let lit = hex_escape_regex.replace_all(&lit, "\\u{fffd}");

        let lit = lit.replace("\\v", "\\x0B");
        let lit = lit.replace("\\a", "\\x07");
        let lit = lit.replace("\\b", "\\x08");
        let lit = lit.replace("\\f", "\\x0C");
        lit
    };
    if allocate {
        format!("{lit}.to_string()")
    } else {
        lit
    }
}
