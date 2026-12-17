use core::fmt::Debug;
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

use gosyn::token::Operator;

use crate::{
    ast::{
        ArrayType, BlockStmt, ConstSpec, Decl, DeclStmt, Declaration, Element, ExprSwitchStmt,
        Expression, Field, File, FuncDecl, FuncLit, FuncType, IfStmt, InstantiatedType,
        InterfaceElem, KeyedElement, NameType, Package, ParenType, PointerType, RangeStmt,
        SelectStmt, SliceType, Spec, Statement, SwitchStmt, Type, TypeSpec, TypeSwitchStmt,
        TypeTerm,
    },
    type_inference::{Context, GoType, ScopeKind},
};

use super::expressions::infer_types_in_expression;

pub fn infer_types_in_type(typ: &Type, context: &mut Context) {
    match typ {
        Type::Interface(interface_type) => {
            for element in &interface_type.elements {
                match element {
                    InterfaceElem::Method(method_elem) => {
                        let mut context = context.next_scope().unwrap();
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
        .collect::<Vec<_>>();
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
                substatute_type_arguments_in_go_type_parameter(&*ptr_type, arguments, context);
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
                substatute_type_arguments_in_type_parameter(&typ, arguments, context);
            (GoType::Type(typ), context)
        }
        // Possible in the result of calls to generic functions.
        GoType::List(items) => (
            GoType::List(
                items
                    .into_iter()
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
                substatute_type_arguments_in_type_parameter(&*array_type.typ, arguments, context);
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
                substatute_type_arguments_in_type_parameter(&*channel_type.typ, arguments, context);
            (Type::channel(channel_type.dir.clone(), typ), context)
        }
        Type::Pointer(pointer_type) => {
            let (typ, context) =
                substatute_type_arguments_in_type_parameter(&*pointer_type.typ, arguments, context);
            (Type::pointer(typ), context)
        }
        Type::Interface(interface_type) => todo!(),
        Type::Paren(paren_type) => {
            substatute_type_arguments_in_type_parameter(&*paren_type.typ, arguments, context)
        }
    }
}
