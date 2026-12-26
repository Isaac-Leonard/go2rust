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
        Context, GoType, ScopeKind, resolve_struct_fields_for_go_type, resolve_type_instantiation,
    },
};

use super::{
    transform_ident,
    types::{AnonymousType, convert_name, convert_struct, generate_type_name},
};

pub fn convert_expr(
    expr: &Expression,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    match expr {
        Expression::Ident(ident) => WithExtraTypeDecls::single(transform_ident(ident)),
        Expression::Operation(op) => {
            let mut extras = vec![];
            let x = convert_expr(&op.x, context, settings).add_to(&mut extras);
            let y =
                op.y.as_ref()
                    .map(|y| convert_expr(y, context, settings).add_to(&mut extras));
            let op: &str = match op.op {
                Operator::AndNot => "&!",
                Operator::Xor if y.is_none() => "!",
                op => op.into(),
            };
            let operation = match y {
                Some(y) => format!("{x} {op} {y}"),
                None => {
                    // We need to handle channel operations
                    if op == "<-" {
                        format!("{x}.recv()")
                    } else {
                        format!("{op}{x}")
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
            LitKind::String => {
                let lit = &lit.value;
                let unicode_escape_regex = regex!["\\\\u(?<e>[0-9a-fA-F]{4})"];
                let lit = unicode_escape_regex.replace_all(&lit, "\\u{$e}");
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

                if lit.starts_with('`') {
                    format!("r#\"{}\"#", &lit[1..(lit.len() - 1)])
                } else {
                    lit.to_string()
                }
            }
            LitKind::Char => {
                let lit = &lit.value;
                let unicode_escape_regex = regex!["\\\\u(?<e>[0-9a-fA-F]{4})"];
                let lit = unicode_escape_regex.replace_all(&lit, "\\u{$e}");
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
                convert_expr(&expr.expr, context, settings);
            let expr = format!("({expr})");
            WithExtraTypeDecls { extras, typ: expr }
        }
        Expression::Call(call) => convert_call(call, context, settings),
        Expression::FuncLit(func) => convert_function_literal(func, context, settings),
        Expression::Selector(selector) => convert_selector(selector, context, settings),
        Expression::Index(index) => convert_index_expr(index, context, settings),
        Expression::CompositeLit(lit) => convert_composite_literal(lit, context, settings, false),
        Expression::Star(pointer) => {
            let WithExtraTypeDecls { typ: expr, extras } =
                convert_expr(&pointer.right, context, settings);
            let expr = format!("*{expr}");
            WithExtraTypeDecls { extras, typ: expr }
        }
        Expression::Slice(slice) => convert_slice(slice, context, settings),
        // TODO Handle variadics properly.
        // We just pass the variable for now as if it wasn't attemting to be flattened.
        // This works most of the time as it is generally used to pass to variadic functions where we also remove the rest parameter from so we end up just passing a vec to a vec in most cases hopefully.
        Expression::Ellipsis(ellipsis) => {
            if let Some(elt) = ellipsis.elt.as_deref() {
                convert_expr(elt, context, settings)
            } else {
                WithExtraTypeDecls::single_str("_")
            }
        }
        // I don't believe these can appear anywhere but in for loops which are handled separately leaving this variant as unused.
        Expression::TypeAssert(type_assertion) => {
            let mut extras = vec![];
            let exp = convert_expr(&type_assertion.left, context, settings).add_to(&mut extras);
            let typ = convert_unnamed_type(&type_assertion.right, context, settings, false)
                .add_to(&mut extras);
            let type_assertion = format!("{exp}.as_type::<{typ}>()");
            WithExtraTypeDecls {
                extras,
                typ: type_assertion,
            }
        }
        // This variant will be removed in future
        Expression::Type(typ) => convert_unnamed_type(typ, context, settings, false),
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
        convert_expr(&call.func, context, settings).add_to(&mut extras)
    };
    if call.dots {
        // unimplemented!("Cannot flatten rest arguments yet");
    }
    let args = call
        .args
        .iter()
        .map(|expr| convert_expr(expr, context, settings).add_to(&mut extras))
        .collect::<Vec<_>>()
        .join(", ");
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
        let typ = convert_unnamed_type(&param.typ, context, settings, false).add_to(&mut extras);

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
        let typ = convert_unnamed_type(&res.typ, context, settings, false).add_to(&mut extras);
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
    match &lit.typ {
        None => convert_lit_value(&lit.val, context, settings),
        Some(typ) => match typ {
            Type::Name(name) => {
                convert_struct_literal(&convert_name(name), &lit.val, context, settings, infered)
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
                    _ => convert_struct_literal(
                        &convert_name(&instantiated.name),
                        &lit.val,
                        context,
                        settings,
                        infered,
                    ),
                }
            }
            Type::Map(map) => convert_map_literal(map, &lit.val, context, settings, infered),
            Type::Array(arr) => convert_array_literal(arr, &lit.val, context, settings, infered),
            Type::Slice(slice) => {
                convert_slice_literal(slice, &lit.val, context, settings, infered)
            }
            Type::Struct(struct_type) => {
                let name = generate_type_name(AnonymousType::Struct(struct_type), settings);
                let mut extras =
                    convert_struct(&name, struct_type, context, settings, "pub ", infered);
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
    name: &str,
    values: &LiteralValue,
    context: &mut Context,
    settings: &mut Settings,
    infered: bool,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let struct_type = context.get_type_or_unknown(name);
    let field_types = resolve_struct_fields_for_go_type(struct_type.0, &struct_type.1);
    let mut fields = vec![];
    // If we can't determine names for fields then we will call `::new` on the struct instead passing the given fields as arguments
    let mut unnamed_fields = false;
    for (i, KeyedElement { key, val }) in values.values.iter().enumerate() {
        let key = key.as_ref().map(|key| match key {
            Element::Expr(Expression::Ident(ident)) => transform_ident(ident),
            // This is just to give a warning
            _ => {
                eprintln!("Warning: Found non identifier key for struct literal");
                convert_element(key, context, settings).add_to(&mut extras)
            }
        });
        let val = match val {
            Element::Expr(expr) => convert_expr(expr, context, settings).add_to(&mut extras),
            Element::LitValue(lit_value) => match &field_types.0.get(i).map(|f| &f.field) {
                Some(Field::Named(named_field)) => convert_composite_literal(
                    &CompositeLit {
                        typ: Some(named_field.typ.clone()),
                        val: lit_value.clone(),
                    },
                    context,
                    settings,
                    infered,
                )
                .add_to(&mut extras),
                Some(Field::Embedded(_)) | None => {
                    convert_lit_value(lit_value, context, settings).add_to(&mut extras)
                }
            },
        };
        if key.is_none() {
            unnamed_fields = true;
        }
        fields.push((key, val))
    }
    let struct_literal = if unnamed_fields {
        let fields = fields
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
            .join(", ");

        format!("{name}::new({fields})")
    } else {
        let fields = fields
            .into_iter()
            .map(|(key, value)| format!("{}: {},", key.unwrap(), value))
            .collect::<Vec<_>>()
            .join("\n");

        format!("{name} {{\n{fields}\n}}")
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
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let key_type = convert_unnamed_type(&map.key, context, settings, infered).add_to(&mut extras);
    let val_type = convert_unnamed_type(&map.val, context, settings, infered).add_to(&mut extras);
    let mut contents = vec![];
    for KeyedElement { key, val } in &val.values {
        let key = key.as_ref().expect("unkeyed map found");
        let key = match key {
            Element::Expr(expr) => convert_expr(expr, context, settings).add_to(&mut extras),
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
            Element::Expr(expr) => convert_expr(expr, context, settings).add_to(&mut extras),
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
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let el_type = convert_unnamed_type(&arr.typ, context, settings, infered).add_to(&mut extras);
    if let Type::Struct(_) = &*arr.typ {
        context
            .scope
            .borrow_mut()
            .add_type(el_type.clone(), GoType::Declared(*arr.typ.clone()));
    }
    let len = convert_expr(&arr.len, context, settings).add_to(&mut extras);
    let mut elements = vec![];
    let mut keyed_elements = vec![];
    for KeyedElement { key, val } in &val.values {
        let key = key.as_ref().map(|key| match key {
            Element::Expr(expr) => convert_expr(expr, context, settings).add_to(&mut extras),
            _ => {
                unreachable!("key for arrays must be integer expressions")
            }
        });

        let val = match val {
            Element::Expr(expr) => convert_expr(expr, context, settings).add_to(&mut extras),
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
        .map(|(key, val)| format!("array.insert({key}, {val});"))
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
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let el_type = convert_unnamed_type(&slice.typ, context, settings, infered).add_to(&mut extras);
    if let Type::Struct(_) = &*slice.typ {
        context
            .scope
            .borrow_mut()
            .add_type(el_type.clone(), GoType::Declared(*slice.typ.clone()));
    }
    let mut elements = vec![];
    for KeyedElement { key, val } in &val.values {
        if key.is_some() {
            unimplemented!("keyed slice literals are not supported")
        }

        let val = match val {
            Element::Expr(expr) => convert_expr(expr, context, settings).add_to(&mut extras),
            Element::LitValue(lit_value) => convert_composite_literal(
                &CompositeLit {
                    typ: Some(Type::Name(NameType::Ident(Ident {
                        name: el_type.clone(),
                    }))),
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
        Element::Expr(expr) => convert_expr(expr, context, settings),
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
    let WithExtraTypeDecls { typ: left, extras } = convert_expr(&selector.x, context, settings);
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
    let left = convert_expr(&index.left, context, settings).add_to(&mut extras);
    let index = convert_expr(&index.index, context, settings).add_to(&mut extras);
    let index = format!("{left}[{index}]");
    WithExtraTypeDecls { extras, typ: index }
}

fn convert_slice(
    slice: &Slice,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let left = convert_expr(&slice.left, context, settings).add_to(&mut extras);
    let index = slice.index.each_ref().map(|index| {
        index
            .as_deref()
            .map(|exp| convert_expr(exp, context, settings).add_to(&mut extras))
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

    let index = format!("{left}[{index}]");
    WithExtraTypeDecls { extras, typ: index }
}
