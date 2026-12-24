use crate::{
    ast::{Field, FuncType, InterfaceElem, Type, TypeTerm},
    type_inference::{Context, ScopeKind},
};

use super::expressions::infer_types_in_expression;

pub fn infer_types_in_type(typ: &Type, context: &mut Context) {
    match typ {
        Type::Interface(interface_type) => {
            for element in &interface_type.elements {
                match element {
                    InterfaceElem::Method(method_elem) => {
                        let mut context = context.next_scope().unwrap();
                        assert_eq!(context.scope.borrow().kind, ScopeKind::InterfaceMethod);
                        infer_types_in_function_type(&method_elem.typ, &mut context)
                    }
                    InterfaceElem::Type(type_elem) => {
                        infer_types_in_type_constraint(type_elem, context)
                    }
                }
            }
        }
        Type::Instantiated(instantiated_type) => {
            for argument in &instantiated_type.arguments {
                infer_types_in_type(argument, context);
            }
        }
        Type::Map(map_type) => {
            infer_types_in_type(&map_type.key, context);
            infer_types_in_type(&map_type.val, context);
        }
        Type::Array(array_type) => {
            infer_types_in_expression(&array_type.len, context);
            infer_types_in_type(&array_type.typ, context);
        }
        Type::Slice(slice_type) => infer_types_in_type(&slice_type.typ, context),
        Type::Function(func_type) => {
            let mut context = context.next_scope().unwrap();
            infer_types_in_function_type(func_type, &mut context)
        }
        Type::Struct(struct_type) => {
            for field in &struct_type.fields {
                match &field.field {
                    Field::Named(named_field) => infer_types_in_type(&named_field.typ, context),
                    Field::Embedded(embedded_field) => {
                        for argument in &embedded_field.type_args {
                            infer_types_in_type(argument, context);
                        }
                    }
                }
            }
        }
        Type::Channel(channel_type) => infer_types_in_type(&channel_type.typ, context),
        Type::Pointer(pointer_type) => infer_types_in_type(&pointer_type.typ, context),
        Type::Paren(paren_type) => infer_types_in_type(&paren_type.typ, context),
        Type::Name(_) => {}
    }
}

pub fn infer_types_in_function_type(func: &FuncType, context: &mut Context) {
    for type_param in &func.typ_params {
        infer_types_in_type_constraint(&type_param.constraint, context);
    }

    for param in &func.params {
        infer_types_in_type(&param.typ, context);
    }

    for param in &func.result {
        infer_types_in_type(&param.typ, context);
    }
}

fn infer_types_in_type_constraint(constraint: &crate::ast::TypeElem, context: &mut Context) {
    for term in &constraint.types {
        match term {
            TypeTerm::Type(typ) => infer_types_in_type(typ, context),
            TypeTerm::UnderLyingType(under_lying_type) => {
                infer_types_in_type(&under_lying_type.typ, context)
            }
        }
    }
}
