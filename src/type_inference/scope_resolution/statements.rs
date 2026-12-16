use gosyn::token::Operator;

use crate::ast::{BlockStmt, DeclStmt, Expression, Statement, SwitchStmt};

use super::{
    GoType, Scope, ScopeKind, add_const_decl_to_scope, add_type_decl_to_scope,
    add_variable_decl_to_scope,
    expressions::{find_idents_in_call, find_idents_in_expression},
    types::find_scopes_in_type,
};

pub fn find_idents_in_statement(statement: &Statement, scope: &mut Scope) {
    match statement {
        Statement::Go(go) => find_idents_in_call(&go.call, scope),
        Statement::If(if_stmt) => find_scopes_in_if(if_stmt, scope),
        Statement::For(for_stmt) => find_scopes_in_for(for_stmt, scope),
        Statement::Send(send_stmt) => find_idents_in_expression(&send_stmt.value, scope),
        Statement::Expr(expr_stmt) => find_idents_in_expression(&expr_stmt.expr, scope),
        Statement::Defer(defer_stmt) => find_idents_in_call(&defer_stmt.call, scope),
        Statement::Block(block_stmt) => {
            let mut sub_scope = scope.new_sub_scope(ScopeKind::Block);
            for stmt in &block_stmt.list {
                find_idents_in_statement(stmt, &mut sub_scope);
            }
        }
        Statement::Range(range_stmt) => find_scopes_in_range(range_stmt, scope),
        Statement::Label(labeled_stmt) => {
            // a labeled statement does not need a new scope unless it's an if or for statement or something in which case a new scope will be made for that statement specificly.
            find_idents_in_statement(&labeled_stmt.stmt, scope)
        }
        Statement::IncDec(inc_dec_stmt) => find_idents_in_expression(&inc_dec_stmt.expr, scope),
        Statement::Assign(assign_stmt) => {
            for exp in &assign_stmt.left {
                find_idents_in_expression(exp, scope);
            }
            for exp in &assign_stmt.right {
                find_idents_in_expression(exp, scope);
            }
        }
        Statement::Return(return_stmt) => {
            for ret in &return_stmt.ret {
                find_idents_in_expression(ret, scope)
            }
        }
        Statement::Switch(switch) => find_scopes_in_switch(switch, scope),
        Statement::Select(select_stmt) => find_scopes_in_select(select_stmt, scope),
        Statement::Declaration(decl_stmt) => match decl_stmt {
            DeclStmt::Type(decl) => add_type_decl_to_scope(decl, scope),
            DeclStmt::Const(decl) => add_const_decl_to_scope(decl, scope),
            DeclStmt::Variable(decl) => add_variable_decl_to_scope(decl, scope),
        },
        Statement::ShortVarDecl(short_var_decl) => {
            for name in &short_var_decl.name {
                scope.add_variable(name.name.clone(), GoType::Unknown, false);
            }
            for value in &short_var_decl.values {
                find_idents_in_expression(value, scope);
            }
        }
        Statement::Branch(_) | Statement::Empty(_) => {
            // These contain no declarations or anonymous functions so we have nothing to do.
        }
    }
}

pub fn find_idents_in_block(block: &BlockStmt, scope: &mut Scope) {
    for statement in &block.list {
        find_idents_in_statement(statement, scope);
    }
}

fn find_scopes_in_switch(switch: &SwitchStmt, scope: &mut Scope) {
    match switch {
        SwitchStmt::Expr(switch) => find_scopes_in_expr_switch(switch, scope),
        SwitchStmt::Type(switch) => find_scopes_in_type_switch(switch, scope),
    }
}

fn find_scopes_in_expr_switch(switch: &crate::ast::ExprSwitchStmt, scope: &mut Scope) {
    let mut scope = scope.new_sub_scope(ScopeKind::ExprSwitch);
    if let Some(init) = switch.init.as_deref() {
        find_idents_in_statement(init, &mut scope);
    }
    if let Some(tag) = &switch.tag {
        find_idents_in_expression(tag, &mut scope);
    }
    for clause in &switch.block.body {
        for expr in &clause.list {
            find_idents_in_expression(expr, &mut scope);
        }
        let mut clause_scope = scope.new_sub_scope(ScopeKind::ExprSwitchBlock);
        for stmt in &clause.body {
            find_idents_in_statement(stmt, &mut clause_scope)
        }
    }
}

fn find_scopes_in_type_switch(switch: &crate::ast::TypeSwitchStmt, scope: &mut Scope) {
    let mut scope = scope.new_sub_scope(ScopeKind::TypeSwitch);
    if let Some(init) = switch.init.as_deref() {
        find_idents_in_statement(init, &mut scope);
    }
    find_idents_in_expression(&switch.tag, &mut scope);
    for clause in &switch.block.body {
        for typ in &clause.list {
            find_scopes_in_type(typ, &mut scope);
        }
        let mut clause_scope = scope.new_sub_scope(ScopeKind::TypeSwitchBlock);
        for typ in &clause.list {
            if let Some(decl) = &switch.decl {
                clause_scope.add_variable(
                    decl.as_str().to_string(),
                    GoType::Declared(typ.clone()),
                    false,
                )
            }
        }
        for stmt in &clause.body {
            find_idents_in_statement(stmt, &mut clause_scope)
        }
    }
}

fn find_scopes_in_select(select_stmt: &crate::ast::SelectStmt, scope: &mut Scope) {
    // TODO Add top level scope for select statements.
    for clause in &select_stmt.body.body {
        let mut scope = scope.new_sub_scope(ScopeKind::CommClause);
        // TODO Look if we need to analyse the comm expression to create sub scopes in the main scope or the clause scope.
        // This should be good for now and is how I believe it should behave.
        if let Some(comm) = clause.comm.as_deref() {
            find_idents_in_statement(comm, &mut scope);
        }
        for stmt in &clause.body {
            find_idents_in_statement(stmt, &mut scope);
        }
    }
}

fn find_scopes_in_range(range_stmt: &crate::ast::RangeStmt, scope: &mut Scope) {
    find_idents_in_expression(&range_stmt.expr, scope);
    let mut scope = scope.new_sub_scope(ScopeKind::Range);
    if range_stmt.op == Some(Operator::Define) {
        if let Some(key) = &range_stmt.key {
            if let Expression::Ident(key) = key {
                scope.add_variable(key.name.clone(), GoType::Unknown, false);
            } else {
                panic!(
                    "Got non-identifier expression in range statement with short variable eclaration, got {key:?}"
                );
            }
        }
        if let Some(value) = &range_stmt.value {
            if let Expression::Ident(value) = value {
                scope.add_variable(value.name.clone(), GoType::Unknown, false);
            } else {
                panic!(
                    "Got non-identifier expression in range statement with short variable eclaration, got {value:?}"
                );
            }
        }
    } else {
        if let Some(key) = &range_stmt.key {
            find_idents_in_expression(key, &mut scope);
        }
        if let Some(value) = &range_stmt.value {
            find_idents_in_expression(value, &mut scope);
        }
    }
    find_idents_in_block(&range_stmt.body, &mut scope);
}

fn find_scopes_in_for(for_stmt: &crate::ast::ForStmt, scope: &mut Scope) {
    let mut scope = scope.new_sub_scope(ScopeKind::For);
    if let Some(init) = for_stmt.init.as_deref() {
        find_idents_in_statement(init, &mut scope)
    }
    if let Some(cond) = for_stmt.cond.as_deref() {
        find_idents_in_statement(cond, &mut scope)
    }
    if let Some(post) = for_stmt.post.as_deref() {
        find_idents_in_statement(post, &mut scope)
    }
    find_idents_in_block(&for_stmt.body, &mut scope);
}

fn find_scopes_in_if(if_stmt: &crate::ast::IfStmt, scope: &mut Scope) {
    // TODO Make a new scope regardless of the init statement.
    let mut scope = scope.new_sub_scope(ScopeKind::If);
    if let Some(init) = &if_stmt.init {
        find_idents_in_statement(init, &mut scope);
    };
    find_idents_in_expression(&if_stmt.cond, &mut scope);
    let mut if_scope = scope.new_sub_scope(ScopeKind::IfBlock);
    find_idents_in_block(&if_stmt.body, &mut if_scope);
    drop(if_scope);
    if let Some(else_stmt) = &if_stmt.else_ {
        // We don't create a separate scope here because one will be created already as the else statement must be an if statement or a block.
        find_idents_in_statement(else_stmt, &mut scope);
    }
}
