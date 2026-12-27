use gosyn::token::{LitKind, Operator};

use crate::{
    ast::{
        ArrayType, Call, Expression, Field, FieldDecl, FuncType, InstantiatedType, NameType,
        Operation, ParenType, PointerType, SliceType, Type,
    },
    type_inference::{Context, GoType},
};

use super::BasicType;

pub fn infer_type_for_expression(expr: &Expression, context: &Context) -> (GoType, Context) {
    match expr {
        Expression::Star(expr) => infer_type_for_expression(&expr.right, context),
        Expression::Call(call) => infer_type_for_call(call, context),
        Expression::Index(index) => {
            let (arr_type, context) = infer_type_for_expression(&index.left, context);
            let (arr_type, context) = resolve_to_base_type(arr_type, context);
            match arr_type {
                GoType::Declared(
                    Type::Array(ArrayType { typ, .. }) | Type::Slice(SliceType { typ }),
                ) => (GoType::Declared(*typ.clone()), context),
                GoType::Basic(BasicType::String) => (GoType::char(), context),
                _ => (GoType::Unknown, context),
            }
        }
        Expression::Slice(slice) => infer_type_for_expression(&slice.left, context),
        Expression::Ident(ident) => {
            let var_type = context.get_variable_or_unknown(ident.name.as_str());
            // In cases like casting, the code isn't referencing a variable but a type, this is not always correct but might as well try
            match &var_type.0 {
                GoType::Unknown => context.get_type_or_unknown(ident.name.as_str()),
                _ => var_type,
            }
        }
        Expression::FuncLit(func_lit) => (GoType::Function(func_lit.typ.clone()), context.clone()),
        // We ignore the ...s here and in rest expressions so in most cases the types should be the same.
        // TODO Make a flatten type to specifically represent this
        Expression::Ellipsis(ellipsis) => {
            if let Some(elt) = &ellipsis.elt {
                infer_type_for_expression(elt, context)
            } else {
                (GoType::Unknown, context.clone())
            }
        }
        Expression::Selector(selector) => {
            let (typ, context) = infer_type_for_expression(&selector.x, context);
            let (fields, context) = resolve_struct_fields_for_go_type(typ, &context);
            for field in fields {
                match field.field {
                    Field::Named(named_field) => {
                        for name in named_field.name {
                            if name == selector.sel {
                                return (GoType::Declared(named_field.typ), context);
                            }
                        }
                    }
                    Field::Embedded(embedded_field) => {
                        eprintln!("Warning: Cannot yet promote embedded struct fields");
                        return (GoType::Unknown, context);
                    }
                }
            }
            (GoType::Unknown, context)
        }
        Expression::BasicLit(basic_lit) => match basic_lit.kind {
            // Inline resolve_type here because we don't actually have an `Ident`, I suspect this branch is never ran but best to be safe.
            LitKind::Ident => context.get_variable_or_unknown(basic_lit.value.as_str()),
            LitKind::String => (GoType::Basic(BasicType::String), context.clone()),
            LitKind::Integer => (GoType::Basic(BasicType::Int), context.clone()),
            LitKind::Float => (GoType::Basic(BasicType::Float), context.clone()),
            LitKind::Imag => (GoType::Basic(BasicType::Imag), context.clone()),
            LitKind::Char => (GoType::Basic(BasicType::Char), context.clone()),
        },
        Expression::Paren(expr) => infer_type_for_expression(&expr.expr, context),
        Expression::TypeAssert(type_assertion) => {
            (type_assertion.right.clone().into(), context.clone())
        }
        Expression::CompositeLit(composite_lit) => {
            if let Some(typ) = &composite_lit.typ {
                (GoType::Declared(typ.clone()), context.clone())
            } else {
                // TODO infer types here
                (GoType::Unknown, context.clone())
            }
        }

        Expression::Operation(op) => infer_type_for_operation(op, context),
        Expression::Type(typ) => (GoType::Type(typ.clone()), context.clone()),
    }
}

pub fn infer_type_for_call(call: &Call, context: &Context) -> (GoType, Context) {
    let (func_type, context) = infer_type_for_expression(&call.func, context);
    match func_type {
        GoType::Declared(Type::Function(func_type)) | GoType::Function(func_type) => {
            let result = func_type
                .result
                .iter()
                .flat_map(|param| {
                    let typ = param.typ.clone();
                    if param.identifiers.is_empty() {
                        vec![typ]
                    } else {
                        param.identifiers.iter().map(|_| typ.clone()).collect()
                    }
                })
                .collect::<Vec<_>>();
            let typ = if result.is_empty() {
                eprintln![
                    "Warning: Attempted to infer type of call to function with no return type"
                ];
                return (GoType::Unknown, context.clone());
            } else if result.len() == 1 {
                GoType::Declared(result[0].clone())
            } else {
                GoType::List(result)
            };
            (typ, context)
        }
        GoType::Unknown => (GoType::Unknown, context),
        other => {
            eprintln!("Warning: Attempted to infer call type of a non-function, got: {other:?}");
            (other, context)
        }
    }
}

pub fn resolve_struct_fields_for_go_type(
    typ: GoType,
    context: &Context,
) -> (Vec<FieldDecl>, Context) {
    match typ {
        GoType::Declared(typ) => resolve_struct_fields_for_type(typ, context),
        GoType::Pointer(ptr_type) => resolve_struct_fields_for_go_type(*ptr_type, context),
        _ => {
            eprintln!("Warning: Attempted to access field of non struct type, got type: {typ:?}");
            (vec![], context.clone())
        }
    }
}

pub fn resolve_struct_fields_for_type(typ: Type, context: &Context) -> (Vec<FieldDecl>, Context) {
    match typ {
        Type::Struct(struct_type) => (struct_type.fields, context.clone()),
        Type::Paren(ParenType { typ }) | Type::Pointer(PointerType { typ }) => {
            resolve_struct_fields_for_type(*typ, context)
        }
        Type::Name(NameType::Ident(name)) => {
            let (typ, context) = context.get_type_or_unknown(name.as_str());
            resolve_struct_fields_for_go_type(typ, &context)
        }
        Type::Instantiated(instantiated_type) => {
            eprintln!("Cannot yet infer types from type arguments");
            (vec![], context.clone())
        }
        _ => {
            eprintln!("Warning: Attempted to access field of non struct type, got type: {typ:?}");
            return (vec![], context.clone());
        }
    }
}

pub fn infer_type_for_operation(op: &Operation, context: &Context) -> (GoType, Context) {
    match op.op {
        Operator::NotEqual
        | Operator::Less
        | Operator::LessEqual
        | Operator::Greater
        | Operator::GreaterEqual
        | Operator::AndAnd
        | Operator::OrOr
        | Operator::Equal
        | Operator::Not => (GoType::Basic(BasicType::Bool), context.clone()),
        Operator::Add => {
            let left_type = infer_type_for_expression(&op.x, context);
            let right_type = if let Some(y) = op.y.as_deref() {
                infer_type_for_expression(y, context)
            } else {
                (GoType::Unknown, context.clone())
            };
            if left_type.0.is_unknown() {
                right_type
            } else {
                left_type
            }
        }
        Operator::Sub => {
            let x_type = infer_type_for_expression(&op.x, context);
            let Some(y) = &op.y else {
                return x_type;
            };
            let y_type = infer_type_for_expression(y, context);
            if x_type.0.is_unknown() {
                y_type
            } else {
                x_type
            }
        }
        Operator::AndNot | Operator::Or | Operator::Shl | Operator::Shr | Operator::Xor => {
            (GoType::Basic(BasicType::Int), context.clone())
        }
        Operator::And => {
            if op.y.is_some() {
                // Bit and
                (GoType::Basic(BasicType::Int), context.clone())
            } else {
                // Address
                let (typ, context) = infer_type_for_expression(&op.x, context);
                (GoType::Pointer(Box::new(typ)), context)
            }
        }
        Operator::Star | Operator::Quo => {
            let left_type = infer_type_for_expression(&op.x, context);
            let right_type = infer_type_for_expression(op.y.as_ref().unwrap(), context);
            if left_type.0.is_unknown() {
                right_type
            } else {
                left_type
            }
        }
        Operator::Rem => (GoType::Basic(BasicType::Int), context.clone()),
        Operator::Arrow => {
            eprintln!("Warning: Cannot yet infer types for channel operations");
            (GoType::Unknown, context.clone())
        }
        other => {
            unreachable!["Found unexpected operator type during type inference, got {other:?}"]
        }
    }
}

/// Resolves through named types and pointer types to find the inherent type.
pub fn resolve_to_base_type(typ: GoType, context: Context) -> (GoType, Context) {
    match typ {
        GoType::TypeParam(_)
        | GoType::List(_)
        | GoType::Type(_)
        | GoType::Basic(_)
        | GoType::Unknown
        | GoType::Function(_) => (typ.clone(), context),
        GoType::Declared(typ) => resolve_base_type_2(typ, context),
        GoType::Pointer(go_type) => resolve_to_base_type(*go_type, context),
    }
}

fn resolve_base_type_2(typ: Type, context: Context) -> (GoType, Context) {
    match typ {
        Type::Name(name_type) => match name_type {
            NameType::Ident(name) => {
                let (typ, context) = context.get_type_or_unknown(name.as_str());
                resolve_to_base_type(typ, context)
            }
            // We just return unknown here because we currently only parse one file at a time and don't examine external packages.
            // TODO Fix this once we start processing imports properly
            _ => (GoType::Unknown, context),
        },
        Type::Instantiated(instantiated_type) => {
            resolve_type_instantiation(instantiated_type, context)
        }
        Type::Map(_)
        | Type::Array(_)
        | Type::Slice(_)
        | Type::Function(_)
        | Type::Struct(_)
        | Type::Channel(_)
        | Type::Interface(_) => (GoType::Declared(typ), context),
        Type::Pointer(PointerType { typ }) | Type::Paren(ParenType { typ }) => {
            resolve_base_type_2(*typ, context)
        }
    }
}

pub fn resolve_type_instantiation(
    instantiated_type: InstantiatedType,
    context: Context,
) -> (GoType, Context) {
    let name = match instantiated_type.name {
        NameType::Ident(name) => name,
        NameType::Qualified(_) => {
            // We cannot yet infer the types of types in other packages so we just return unknown.
            return (GoType::Unknown, context);
        }
    };
    let arguments = instantiated_type
        .arguments
        .iter()
        .map(|argument| GoType::Declared(argument.clone()))
        .collect();
    let (typ, context) = context.get_type_or_unknown(name.as_str());
    substatute_type_arguments_in_go_type_parameter(&typ, &arguments, &context)
}

fn substatute_type_arguments_in_go_type_parameter(
    parameter: &GoType,
    arguments: &Vec<GoType>,
    context: &Context,
) -> (GoType, Context) {
    match parameter {
        // Something has gone wrong here but what else should we do?
        GoType::Basic(_) | GoType::Unknown => (parameter.clone(), context.clone()),
        GoType::Pointer(ptr_type) => {
            let (typ, context) =
                substatute_type_arguments_in_go_type_parameter(ptr_type, arguments, context);
            (GoType::Pointer(Box::new(typ)), context)
        }
        GoType::Function(func_type) => {
            let (typ, context) =
                substitute_type_arguments_in_function_type(func_type, arguments, context);
            (GoType::Function(typ), context)
        }
        GoType::Declared(typ) => {
            let (typ, context) =
                substatute_type_arguments_in_type_parameter(typ, arguments, context);
            (GoType::Declared(typ), context)
        }
        GoType::TypeParam(type_elem) => {
            substatute_arguments_in_type_constraint(type_elem, arguments, context)
        }
        GoType::Type(typ) => {
            let (typ, context) =
                substatute_type_arguments_in_type_parameter(typ, arguments, context);
            (GoType::Type(typ), context)
        }
        // Possible in the result of calls to generic functions.
        GoType::List(items) => (
            GoType::List(
                items
                    .iter()
                    .map(|typ| {
                        substatute_type_arguments_in_type_parameter(typ, arguments, context).0
                    })
                    .collect(),
            ),
            context.clone(),
        ),
    }
}

fn substatute_arguments_in_type_constraint(
    type_elem: &crate::ast::TypeElem,
    arguments: &[GoType],
    context: &Context,
) -> (GoType, Context) {
    todo!()
}

fn substitute_type_arguments_in_function_type(
    func_type: &FuncType,
    arguments: &[GoType],
    context: &Context,
) -> (FuncType, Context) {
    todo!()
}

fn substatute_type_arguments_in_type_parameter(
    typ: &Type,
    arguments: &[GoType],
    context: &Context,
) -> (Type, Context) {
    match typ {
        Type::Name(name) => match name {
            NameType::Ident(ident) => todo!(),
            NameType::Qualified(qualified_name) => todo!(),
        },
        Type::Instantiated(instantiated_type) => todo!(),
        Type::Map(map_type) => todo!(),
        Type::Array(array_type) => {
            let (typ, context) =
                substatute_type_arguments_in_type_parameter(&array_type.typ, arguments, context);
            (Type::array(*array_type.len.clone(), typ), context)
        }
        Type::Slice(slice_type) => {
            let (typ, context) = substatute_type_arguments_in_type_parameter(
                &slice_type.typ.clone(),
                arguments,
                context,
            );
            (Type::slice(typ), context)
        }
        Type::Function(func_type) => {
            let (typ, context) =
                substitute_type_arguments_in_function_type(func_type, arguments, context);
            (Type::Function(typ), context)
        }
        Type::Struct(struct_type) => todo!(),
        Type::Channel(channel_type) => {
            let (typ, context) =
                substatute_type_arguments_in_type_parameter(&channel_type.typ, arguments, context);
            (Type::channel(channel_type.dir.clone(), typ), context)
        }
        Type::Pointer(pointer_type) => {
            let (typ, context) =
                substatute_type_arguments_in_type_parameter(&pointer_type.typ, arguments, context);
            (Type::pointer(typ), context)
        }
        Type::Interface(_interface_type) => todo!(),
        Type::Paren(paren_type) => {
            substatute_type_arguments_in_type_parameter(&paren_type.typ, arguments, context)
        }
    }
}

pub fn type_has_lifetime(typ: &Type, context: &Context) -> bool {
    match typ {
        Type::Name(name_type) => name_type_has_lifetime(name_type, context),
        Type::Map(map_type) => {
            type_has_lifetime(&map_type.key, context) || type_has_lifetime(&map_type.val, context)
        }
        Type::Array(array_type) => type_has_lifetime(&array_type.typ, context),
        Type::Slice(_slice_type) => true,
        Type::Struct(struct_type) => {
            for field in &struct_type.fields {
                match &field.field {
                    Field::Named(named_field) => {
                        if type_has_lifetime(&named_field.typ, context) {
                            return true;
                        }
                    }
                    Field::Embedded(embedded_field) => {
                        if embedded_field.pointer {
                            return true;
                        }
                        for argument in &embedded_field.type_args {
                            if type_has_lifetime(argument, context) {
                                return true;
                            }
                        }
                        return name_type_has_lifetime(&embedded_field.typ, context);
                    }
                }
            }
            false
        }
        Type::Channel(_channel_type) => false,
        Type::Pointer(_pointer_type) => true,
        Type::Paren(paren_type) => type_has_lifetime(&paren_type.typ, context),
        // TODO These need further analysis but for now we return false
        Type::Interface(_) | Type::Function(_) | Type::Instantiated(_) => false,
    }
}

pub fn go_type_has_lifetime(typ: &GoType, context: &Context) -> bool {
    match typ {
        // In some cases here strings do have lifetimes for `&str` but we don't yet perform that level of analysis
        // TODO Perform analysis for `&str`
        GoType::Basic(_basic_type) => false,
        // Assume false here
        // TODO Check properly
        GoType::Function(_func_type) => false,
        GoType::Declared(typ) => type_has_lifetime(typ, context),
        GoType::Unknown => false,
        GoType::TypeParam(_type_elem) => false,
        GoType::Type(_) => false,
        GoType::Pointer(_go_type) => true,
        GoType::List(items) => {
            for typ in items {
                if type_has_lifetime(typ, context) {
                    return true;
                }
            }
            false
        }
    }
}

fn name_type_has_lifetime(name: &NameType, context: &Context) -> bool {
    match name {
        // We currently don't process out of package inference so we assume false for now.
        // TODO Process out of package inference
        NameType::Qualified(_) => false,
        NameType::Ident(name) => {
            let (typ, context) = context.get_type_or_unknown(name.as_str());
            go_type_has_lifetime(&typ, &context)
        }
    }
}

#[cfg(test)]
mod test {
    use std::{assert_matches, cell::RefCell, rc::Rc};

    use gosyn::{Parser, token::LitKind};

    use crate::{
        ast::{ArrayType, BasicLit, Expression, NameType, SliceType, Type},
        type_inference::{
            BasicType, Context, GoType, Scope, scope_resolution::find_idents_in_file,
            type_assignment::infer_types_for_file,
        },
    };

    fn infer_types_for(src: &'static str) -> Context {
        let mut parser = Parser::from(src);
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
        Context::new(scope)
    }

    #[test]
    fn var_with_value_true_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool=true");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_false_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool=false");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_iota_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar is_bool=iota");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_int_value_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar is_int=5");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_float_value_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar pi=3.1415");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("pi").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_imaginary_value_is_infered_as_imaginary() {
        let mut context = infer_types_for("package main\nvar complex = 5i");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("complex").0,
            GoType::Basic(BasicType::Imag)
        );
    }

    #[test]
    fn var_with_string_value_is_infered_as_string() {
        let mut context = infer_types_for("package main\nvar is_string=\"hello world\"");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_string").0,
            GoType::Basic(BasicType::String)
        );
    }

    #[test]
    fn var_with_value_less_than_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a < b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_greater_than_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a > b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_less_than_or_equal_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a <= b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_greater_than_or_equal_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a >= b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_logical_equal_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a == b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_logical_not_equal_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a != b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_logical_and_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a == b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_logical_or_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= a || b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_logical_not_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar is_bool= !a");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    // Only one test here to check that constants are being infered as expected.
    // Most of the above tests are more testing the correctness of the inference for different operations which is unrelated to the actual declaration being infered.
    #[test]
    fn const_with_value_true_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nconst is_bool=true");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("is_bool").0,
            GoType::Basic(BasicType::Bool)
        );
    }

    #[test]
    fn var_with_value_string_addition_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar str= \"hello\" + \"world\"");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("str").0,
            GoType::Basic(BasicType::String)
        );
    }

    #[test]
    fn var_with_value_string_and_unknown_addition_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar str= \"hello\" + world");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("str").0,
            GoType::Basic(BasicType::String)
        );
    }

    #[test]
    fn var_with_value_unknown_and_string_addition_operation_is_infered_as_bool() {
        let mut context = infer_types_for("package main\nvar str= hello + \"world\"");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("str").0,
            GoType::Basic(BasicType::String)
        );
    }

    #[test]
    fn var_with_value_integer_addition_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 1 + 2");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_int_and_unknown_addition_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 2 + unknown");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_unknown_and_integer_addition_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= unknown + 3");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_float_addition_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 1.0 + 2.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_float_and_unknown_addition_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 2.0 + unknown");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_unknown_and_float_addition_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= unknown + 3.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_integer_subtraction_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 1 - 2");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_int_and_unknown_subtraction_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 2 - unknown");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_unknown_and_integer_subtraction_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= unknown - 3");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_float_subtraction_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 1.0 - 2.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_float_and_unknown_subtraction_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 2.0 - unknown");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_unknown_and_float_subtraction_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= unknown - 3.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_negative_float_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= -3.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_negative_int_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= -3");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_notand_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a&^b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_and_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a&b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_xor_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a^b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_or_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a|b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_rhs_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a>>b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_lhs_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a<<b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_rem_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a%b");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_int_mul_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 3*2");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_int_and_unknown_mul_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 3*a");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_unknown_and_int_mul_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a*3");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_float_mul_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 3.0*2.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_float_and_unknown_mul_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 3.0*a");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_unknown_and_float_mul_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= a*3.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_int_quo_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 3/2");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_int_and_unknown_quo_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= 3/a");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_unknown_and_int_quo_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar int= a/3");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Basic(BasicType::Int)
        );
    }

    #[test]
    fn var_with_value_float_quo_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 3.0/2.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_float_and_unknown_quo_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= 3.0/a");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_unknown_and_float_quo_operation_is_infered_as_float() {
        let mut context = infer_types_for("package main\nvar float= a/3.0");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("float").0,
            GoType::Basic(BasicType::Float)
        );
    }

    #[test]
    fn var_with_value_address_to_int_operation_is_infered_as_pointer_to_int() {
        let mut context = infer_types_for("package main\nvar int= &3");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Pointer(typ) if typ.is_int()
        );
    }

    #[test]
    fn var_with_value_dereference_for_pointer_int_operation_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar intptr= &3\nvar int = *intptr");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Pointer(typ) if typ.is_int()
        );
    }

    #[test]
    fn var_with_value_from_call_of_int_is_infered_as_int() {
        let mut context = infer_types_for("package main\nfunc getint()int{}\nvar int = getint()");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str()=="int"
        );
    }

    #[test]
    fn var_with_value_of_int_array_is_infered_as_int_array() {
        let mut context = infer_types_for("package main\nvar arr=[2]int{4,3}");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("arr").0,
            GoType::Declared(Type::Array(_))
        );
        let (GoType::Declared(Type::Array(ArrayType { len, typ })), _) =
            file_context.get_variable_or_unknown("arr")
        else {
            unreachable!("Just used match_assert to check this is true")
        };

        assert_matches!(
        *            len,
                    Expression::BasicLit(BasicLit {
                        kind: LitKind::Integer,
                        value,
                    }) if value.as_str() == "2"
                );

        assert_matches!(*typ, Type::Name(NameType::Ident(name)) if name.as_str() == "int");
    }

    #[test]
    fn var_with_value_of_int_slice_is_infered_as_int_slice() {
        let mut context = infer_types_for("package main\nvar slice=[]int{4,3}");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("slice").0,
            GoType::Declared(Type::Slice(_))
        );
        let (GoType::Declared(Type::Slice(SliceType { typ })), _) =
            file_context.get_variable_or_unknown("slice")
        else {
            unreachable!("Just used match_assert to check this is true")
        };

        assert_matches!(*typ, Type::Name(NameType::Ident(name)) if name.as_str() == "int");
    }

    #[test]
    fn var_with_value_from_index_of_int_array_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar arr=[2]int{4,3}\nvar int = arr[0]");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str()=="int"
        );
    }

    #[test]
    fn var_with_value_from_index_of_int_slice_is_infered_as_int() {
        let mut context = infer_types_for("package main\nvar slice=[]int{4,3}\nvar int = slice[0]");
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str()=="int"
        );
    }

    #[test]
    fn var_with_value_of_struct_is_infered_as_that_struct() {
        let mut context = infer_types_for(
            "package main\ntype test struct {first int}\nvar test_struct=test {first:5}",
        );
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("test_struct").0,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "test"
        );
        // We just check this, if we're getting the correct shape then it's correct and we don't need to test further.
        // TODO add tests to check types are created properly maybe though we do have the full tests to check they're transformed to rust correctly.
        assert_matches!(
            file_context.get_type_or_unknown("test").0,
            GoType::Declared(Type::Struct(_))
        );
    }

    #[test]
    fn var_with_value_of_plain_struct_int_field_is_infered_as_int() {
        let mut context = infer_types_for(
            "package main\ntype test struct {first int}\nvar test_struct=test {first:5}\nvar int=test_struct.first",
        );
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "int"
        );
    }

    #[test]
    fn var_with_value_of_pointer_struct_int_field_is_infered_as_int() {
        let mut context = infer_types_for(
            "package main\ntype test struct {first int}\nvar test_struct=&test {first:5}\nvar int=test_struct.first",
        );
        let file_context = context.next_scope().unwrap();
        assert_matches!(
            file_context.get_variable_or_unknown("int").0,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "int"
        );
    }
}
