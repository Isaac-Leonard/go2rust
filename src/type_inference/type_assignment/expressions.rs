use crate::{
    ast::{Element, Expression, FuncLit, KeyedElement},
    type_inference::{Context, ScopeKind},
};

use super::{statements::infer_types_in_block_statement, types::infer_types_in_type};

pub fn infer_types_in_expression(expr: &Expression, context: &mut Context) {
    match expr {
        Expression::Call(call) => infer_types_in_call(call, context),
        Expression::Index(index) => {
            infer_types_in_expression(&index.left, context);
            infer_types_in_expression(&index.index, context);
        }
        Expression::IndexList(index_list) => {
            infer_types_in_expression(&index_list.left, context);
            for index in &index_list.indices {
                infer_types_in_expression(index, context);
            }
        }
        Expression::Slice(slice) => {
            infer_types_in_expression(&slice.left, context);
            for index in slice.index.iter().flatten() {
                infer_types_in_expression(index, context);
            }
        }
        Expression::FuncLit(func_lit) => infer_types_in_func_lit(func_lit, context),
        Expression::Ellipsis(ellipsis) => {
            if let Some(elt) = ellipsis.elt.as_deref() {
                infer_types_in_expression(elt, context);
            }
        }
        Expression::Selector(selector) => infer_types_in_expression(&selector.x, context),
        Expression::Star(star_expression) => {
            infer_types_in_expression(&star_expression.right, context)
        }
        Expression::Paren(paren_expression) => {
            infer_types_in_expression(&paren_expression.expr, context)
        }
        Expression::TypeAssert(type_assertion) => {
            infer_types_in_expression(&type_assertion.left, context);
            if let Some(typ) = type_assertion.right.as_deref() {
                infer_types_in_type(typ, context);
            };
        }
        Expression::CompositeLit(composite_lit) => {
            infer_types_in_type(&composite_lit.typ, context);
            infer_types_in_literal_value(&composite_lit.val, context);
        }
        Expression::List(expressions) => {
            for exp in expressions {
                infer_types_in_expression(exp, context)
            }
        }
        Expression::Operation(operation) => {
            infer_types_in_expression(&operation.x, context);
            if let Some(y) = operation.y.as_deref() {
                infer_types_in_expression(y, context);
            }
        }
        Expression::Type(typ) => infer_types_in_type(typ, context),
        Expression::BasicLit(_) | Expression::Ident(_) | Expression::Range(_) => {}
    }
}

pub fn infer_types_in_call(call: &crate::ast::Call, context: &mut Context) {
    infer_types_in_expression(&call.func, context);
    for argument in &call.args {
        infer_types_in_expression(argument, context);
    }
}

fn infer_types_in_func_lit(func_lit: &FuncLit, context: &mut Context) {
    // I don't think we can have type parameters here and all argument and result types are named so we should just be good to infer the types in the function body like a normal statement.
    let mut context = context.next_scope().unwrap();
    if context.scope.borrow().kind != ScopeKind::FunctionLit {
        panic!(
            "scope: {:?}\nfunction: {:?}",
            context.scope.borrow(),
            func_lit
        );
    };
    infer_types_in_block_statement(&func_lit.body, &mut context)
}

fn infer_types_in_literal_value(val: &crate::ast::LiteralValue, context: &mut Context) {
    for KeyedElement { key, val } in &val.values {
        if let Some(key) = key {
            infer_types_in_element(key, context);
        }
        infer_types_in_element(val, context);
    }
}

fn infer_types_in_element(val: &Element, context: &mut Context) {
    match val {
        Element::Expr(expression) => infer_types_in_expression(expression, context),
        Element::LitValue(literal_value) => infer_types_in_literal_value(literal_value, context),
    }
}
