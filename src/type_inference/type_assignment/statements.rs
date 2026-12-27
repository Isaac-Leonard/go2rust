use gosyn::token::Operator;

use crate::{
    ast::{
        ArrayType, BlockStmt, DeclStmt, ExprSwitchStmt, Expression, IfStmt, RangeStmt, SelectStmt,
        SliceType, Statement, SwitchStmt, Type, TypeSwitchStmt,
    },
    type_inference::{
        BasicType, Context, GoType, ScopeKind, infer_type_for_expression, resolve_to_base_type,
        type_assignment::{expressions::infer_types_in_expression, types::infer_types_in_type},
    },
};

use super::{
    expressions::infer_types_in_call, infer_types_for_decl, infer_types_for_spec,
    infer_types_in_type_decl,
};

pub fn infer_types_in_stmt(stmt: &Statement, context: &mut Context) {
    match stmt {
        Statement::Go(go_stmt) => infer_types_in_call(&go_stmt.call, context),
        Statement::If(if_stmt) => infer_types_in_if_statement(if_stmt, context),
        Statement::For(for_stmt) => infer_types_for_for_statement(for_stmt, context),
        Statement::Send(send_stmt) => infer_types_in_expression(&send_stmt.value, context),
        Statement::Expr(expr_stmt) => infer_types_in_expression(&expr_stmt.expr, context),
        Statement::Defer(defer_stmt) => infer_types_in_call(&defer_stmt.call, context),
        Statement::Block(block_stmt) => {
            let mut context = context.next_scope().unwrap();
            infer_types_in_block_statement(block_stmt, &mut context)
        }
        Statement::Range(range_stmt) => infer_types_in_range_statement(range_stmt, context),
        Statement::Label(labeled_stmt) => infer_types_in_stmt(&labeled_stmt.stmt, context),
        Statement::IncDec(inc_dec_stmt) => infer_types_in_expression(&inc_dec_stmt.expr, context),
        Statement::Assign(assign_stmt) => {
            for exp in &assign_stmt.left {
                infer_types_in_expression(exp, context);
            }
            for exp in &assign_stmt.right {
                infer_types_in_expression(exp, context);
            }
        }
        Statement::Return(return_stmt) => {
            for exp in &return_stmt.ret {
                infer_types_in_expression(exp, context);
            }
        }
        Statement::Switch(switch_stmt) => infer_types_in_switch_statement(switch_stmt, context),
        Statement::Select(select_stmt) => infer_types_in_select_statement(select_stmt, context),
        Statement::Declaration(decl_stmt) => match decl_stmt {
            DeclStmt::Type(decl) => infer_types_in_type_decl(decl, context),
            DeclStmt::Const(decl) => infer_types_for_decl(decl, context),
            DeclStmt::Variable(decl) => infer_types_for_decl(decl, context),
        },
        Statement::ShortVarDecl(short_var_decl) => infer_types_for_spec(short_var_decl, context),
        Statement::Empty(_) | Statement::Branch(_) => {}
    }
}

pub fn infer_types_in_block_statement(block: &BlockStmt, context: &mut Context) {
    for stmt in &block.list {
        infer_types_in_stmt(stmt, context);
    }
}

fn infer_types_in_switch_statement(switch_stmt: &SwitchStmt, context: &mut Context) {
    match switch_stmt {
        SwitchStmt::Expr(expr_switch_stmt) => {
            infer_types_in_expr_switch_statement(expr_switch_stmt, context)
        }
        SwitchStmt::Type(type_switch_stmt) => {
            infer_types_in_type_switch_statement(type_switch_stmt, context)
        }
    }
}

fn infer_types_in_expr_switch_statement(switch_stmt: &ExprSwitchStmt, context: &mut Context) {
    let mut context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::ExprSwitch);
    if let Some(init) = switch_stmt.init.as_deref() {
        infer_types_in_stmt(init, &mut context);
    }
    if let Some(tag) = &switch_stmt.tag {
        infer_types_in_expression(tag, &mut context)
    }

    for clause in &switch_stmt.block.body {
        for exp in &clause.list {
            infer_types_in_expression(exp, &mut context);
        }
        let mut context = context.next_scope().unwrap();
        assert_eq!(context.scope.borrow().kind, ScopeKind::ExprSwitchBlock);
        for stmt in &clause.body {
            infer_types_in_stmt(stmt, &mut context);
        }
    }
}

fn infer_types_in_type_switch_statement(switch_stmt: &TypeSwitchStmt, context: &mut Context) {
    let mut context = context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::TypeSwitch);
    if let Some(init) = switch_stmt.init.as_deref() {
        infer_types_in_stmt(init, &mut context);
    }
    infer_types_in_expression(&switch_stmt.tag, &mut context);

    for clause in &switch_stmt.block.body {
        for typ in &clause.list {
            // Note We don't need to do anything here with the possible variable declaration in the type guard as it is done during the scope resolution phase as all of the types are declared outright.
            infer_types_in_type(typ, &mut context);
        }
        let mut context = context.next_scope().unwrap();
        assert_eq!(context.scope.borrow().kind, ScopeKind::TypeSwitchBlock);
        for stmt in &clause.body {
            infer_types_in_stmt(stmt, &mut context);
        }
    }
}

fn infer_types_in_select_statement(select_stmt: &SelectStmt, context: &mut Context) {
    for clause in &select_stmt.body.body {
        let mut context = context.next_scope().unwrap();
        assert_eq!(context.scope.borrow().kind, ScopeKind::CommClause);
        if let Some(comm) = &clause.comm {
            infer_types_in_stmt(comm, &mut context);
        }
        for stmt in &clause.body {
            infer_types_in_stmt(stmt, &mut context);
        }
    }
}

fn infer_types_in_range_statement(range_stmt: &RangeStmt, context: &mut Context) {
    infer_types_in_expression(&range_stmt.expr, context);
    let Some(mut context) = context.next_scope() else {
        panic!("{:?}", context.scope)
    };
    assert_eq!(context.scope.borrow().kind, ScopeKind::Range);
    if range_stmt.op == Some(Operator::Define) {
        let (range_type, range_context) = infer_type_for_expression(&range_stmt.expr, &context);
        let (range_type, _) = resolve_to_base_type(range_type, range_context);
        // We duplicate the type for range expression types that can only have one iterator and trust that only one iteration variable is present.
        let (key, value) = match range_type {
            GoType::Basic(BasicType::Int) => (GoType::int(), GoType::int()),
            GoType::Basic(BasicType::String) => (GoType::int(), GoType::char()),
            GoType::Function(func_type) => (GoType::Unknown, GoType::Unknown),
            GoType::Declared(Type::Map(map)) => ((*map.key).into(), (*map.val).into()),
            GoType::Declared(
                Type::Slice(SliceType { typ }) | Type::Array(ArrayType { typ, .. }),
            ) => (GoType::int(), (*typ).into()),
            _ => (GoType::Unknown, GoType::Unknown),
        };
        if let Some(Expression::Ident(name)) = &range_stmt.key {
            context.set_local_variable(name.as_str(), key);
        }
        if let Some(Expression::Ident(name)) = &range_stmt.value {
            context.set_local_variable(name.as_str(), value);
        }
    }
    infer_types_in_block_statement(&range_stmt.body, &mut context);
}

fn infer_types_for_for_statement(for_stmt: &crate::ast::ForStmt, context: &mut Context) {
    let mut context = context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::For);
    if let Some(init) = for_stmt.init.as_deref() {
        infer_types_in_stmt(init, &mut context);
    }
    if let Some(cond) = for_stmt.cond.as_deref() {
        infer_types_in_stmt(cond, &mut context);
    }
    if let Some(post) = for_stmt.post.as_deref() {
        infer_types_in_stmt(post, &mut context);
    }
    infer_types_in_block_statement(&for_stmt.body, &mut context);
}

fn infer_types_in_if_statement(if_stmt: &IfStmt, context: &mut Context) {
    let mut context = context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::If);
    if let Some(init) = if_stmt.init.as_deref() {
        infer_types_in_stmt(init, &mut context);
    };
    infer_types_in_expression(&if_stmt.cond, &mut context);
    infer_types_in_block_statement(&if_stmt.body, &mut context.next_scope().unwrap());
    if let Some(else_) = if_stmt.else_.as_deref() {
        infer_types_in_stmt(else_, &mut context);
    }
}
