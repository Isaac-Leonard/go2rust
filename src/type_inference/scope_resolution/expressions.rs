use crate::ast::{Call, Element, Expression, KeyedElement, LiteralValue};

use super::{
    Scope, ScopeKind,
    statements::find_idents_in_block,
    types::{find_scopes_in_type, get_scope_for_function_type},
};

pub fn find_idents_in_expression(exp: &Expression, scope: &mut Scope) {
    match exp {
        Expression::Index(index) => {
            find_idents_in_expression(&index.left, scope);
            find_idents_in_expression(&index.index, scope);
        }
        Expression::Operation(op) => {
            find_idents_in_expression(&op.x, scope);
            if let Some(right) = &op.y {
                find_idents_in_expression(right, scope);
            }
        }
        Expression::List(list) => {
            for exp in list {
                find_idents_in_expression(exp, scope);
            }
        }
        Expression::Call(call) => find_idents_in_call(call, scope),
        Expression::IndexList(index_list) => {
            find_idents_in_expression(&index_list.left, scope);
            for index in &index_list.indices {
                find_idents_in_expression(index, scope);
            }
        }
        Expression::Slice(slice) => {
            find_idents_in_expression(&slice.left, scope);
            for index in slice.index.iter().flatten() {
                find_idents_in_expression(index, scope);
            }
        }
        Expression::FuncLit(func_lit) => find_scopes_in_func_lit(func_lit, scope),
        Expression::Ellipsis(ellipsis) => {
            if let Some(elt) = ellipsis.elt.as_deref() {
                find_idents_in_expression(elt, scope)
            }
        }
        Expression::Selector(selector) => find_idents_in_expression(&selector.x, scope),
        Expression::Range(range_expr) => find_idents_in_expression(&range_expr.right, scope),
        Expression::Star(star_expression) => {
            find_idents_in_expression(&star_expression.right, scope)
        }
        Expression::Paren(paren_expression) => {
            find_idents_in_expression(&paren_expression.expr, scope)
        }
        Expression::TypeAssert(type_assertion) => {
            find_idents_in_expression(&type_assertion.left, scope);
            if let Some(right) = &type_assertion.right {
                find_scopes_in_type(right, scope);
            }
        }
        Expression::CompositeLit(composite_lit) => {
            find_scopes_in_type(&composite_lit.typ, scope);
            find_scopes_in_literal_value(&composite_lit.val, scope)
        }
        Expression::Type(typ) => find_scopes_in_type(typ, scope),
        Expression::Ident(_) | Expression::BasicLit(_) => {}
    }
}

pub fn find_idents_in_call(call: &Call, scope: &mut Scope) {
    find_idents_in_expression(&call.func, scope);
    for arg in &call.args {
        find_idents_in_expression(arg, scope);
    }
}

fn find_scopes_in_func_lit(func_lit: &crate::ast::FuncLit, scope: &mut Scope) {
    let mut scope = &mut get_scope_for_function_type(&func_lit.typ, ScopeKind::FunctionLit, scope);
    find_idents_in_block(&func_lit.body, &mut scope);
}

fn find_scopes_in_literal_value(val: &LiteralValue, scope: &mut Scope) {
    for KeyedElement { key, val } in &val.values {
        if let Some(key) = key {
            match key {
                Element::Expr(expression) => find_idents_in_expression(expression, scope),
                Element::LitValue(literal_value) => {
                    find_scopes_in_literal_value(literal_value, scope)
                }
            }
        }
        match val {
            Element::Expr(expression) => find_idents_in_expression(expression, scope),
            Element::LitValue(literal_value) => find_scopes_in_literal_value(literal_value, scope),
        };
    }
}
