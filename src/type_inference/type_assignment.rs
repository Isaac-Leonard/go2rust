use core::fmt::Debug;
use std::{cell::RefCell, rc::Rc};

use gosyn::token::{LitKind, Operator};

use crate::ast::{
    ArrayType, DeclStmt, Field, FieldDecl, IfStmt, NameType, Operation, ParenType, PointerType,
    RangeStmt, SliceType, Spec, Type, TypeSpec,
};
use crate::{
    ast::{
        BlockStmt, ConstSpec, Decl, Declaration, Expression, File, FuncDecl, Ident, Statement,
        VarSpec,
    },
    type_inference::{Context, GoType, Scope},
};

use super::infer_type_for_expression;

pub fn infer_types_for_file(ast: &File, scope: Rc<RefCell<Scope>>) {
    let mut context = Context::new(scope);
    let mut context = context.next_scope().unwrap();
    for decl in &ast.decl {
        match decl {
            Declaration::Function(func_decl) => infer_types_for_func_decl(func_decl, &mut context),
            // I don't believe there's anything to actually do here
            Declaration::Type(decl) => {}
            Declaration::Const(decl) => infer_types_for_decl(decl, &mut context),
            Declaration::Variable(decl) => infer_types_for_decl(decl, &mut context),
        }
    }
}

fn infer_types_for_func_decl(func_decl: &FuncDecl, context: &mut Context) {
    // this type_decl should already be correctly added to the program scope so we don't need to do that.
    let mut context = context.next_scope().unwrap();
    if let Some(body) = &func_decl.body {
        infer_types_in_block_statement(body, &mut context);
    }
}

fn infer_types_in_block_statement(block: &BlockStmt, mut context: &mut Context) {
    for stmt in &block.list {
        infer_types_in_stmt(stmt, context);
    }
}

fn infer_types_in_stmt(stmt: &Statement, context: &mut Context) {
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
            DeclStmt::Type(decl) => {}
            DeclStmt::Const(decl) => infer_types_for_decl(decl, context),
            DeclStmt::Variable(decl) => infer_types_for_decl(decl, context),
        },
        Statement::ShortVarDecl(short_var_decl) => infer_types_for_spec(short_var_decl, context),
        Statement::Empty(_) | Statement::Branch(_) => {}
    }
}

fn infer_types_in_switch_statement(switch_stmt: &crate::ast::SwitchStmt, context: &mut Context) {
    todo!()
}

fn infer_types_in_range_statement(range_stmt: &RangeStmt, context: &mut Context) {
    let mut context = context.next_scope().unwrap();
    let (range_type, range_context) = infer_type_for_expression(&range_stmt.expr, &mut context);
    let range_typ = resolve_to_base_type(range_type, range_context);
}

fn resolve_to_base_type(typ: GoType, context: Context) -> (GoType, Context) {
    match typ {
        GoType::TypeParam(_)
        | GoType::List(_)
        | GoType::Type(_)
        | GoType::Basic(_)
        | GoType::Unknown
        | GoType::Function(_) => (typ.clone(), context),
        GoType::Declared(_) => todo![],
        GoType::Pointer(go_type) => todo!(),
    }
}

fn infer_types_in_select_statement(select_stmt: &crate::ast::SelectStmt, context: &mut Context) {
    todo!()
}

fn infer_types_for_for_statement(for_stmt: &crate::ast::ForStmt, context: &mut Context) {
    todo!()
}

fn infer_types_in_call(call: &crate::ast::Call, context: &mut Context) {
    todo!()
}

fn infer_types_in_expression(expr: &Expression, context: &mut Context) {
    todo!()
}

fn infer_types_in_if_statement(if_stmt: &IfStmt, context: &mut Context) {
    let mut context = if let Some(init) = if_stmt.init.as_deref() {
        let mut context = context.next_scope().unwrap();
        infer_types_in_stmt(init, &mut context);
        context
    } else {
        context.clone()
    };
    let mut context = context.next_scope().unwrap();
    infer_types_in_block_statement(&if_stmt.body, &mut context);
    if let Some(else_) = if_stmt.else_.as_deref() {
        infer_types_in_stmt(else_, &mut context);
    }
}

fn infer_types_for_decl<S: Spec + Debug>(decl: &Decl<S>, context: &mut Context) {
    for spec in &decl.specs {
        infer_types_for_spec(spec, context);
    }
}

fn infer_types_for_spec<S: Spec + Debug>(spec: &S, context: &mut Context) {
    if spec.names().len() == spec.values().len() {
        for (name, value) in spec.names().iter().zip(spec.values()) {
            if context.get_local_variable(&name.name).unwrap().is_unknown() {
                context
                    .set_local_variable(name.as_str(), infer_type_for_expression(value, context).0);
            };
        }
    } else {
        todo![
            "Cannot yet infer types for functions with multiple return types or type assertions, got declaration {spec:?}"
        ]
    }
}

#[cfg(test)]
pub mod test {
    use std::{assert_matches, cell::RefCell, rc::Rc};

    use gosyn::{Parser, token::LitKind};

    use crate::{
        ast::{
            ArrayType, BasicLit, Expression, Field, NameType, NamedField, SliceType, StructType,
            Type,
        },
        type_inference::{BasicType, Context, GoType, find_use_idents},
    };

    use crate::type_inference::infer_types_for_file;

    fn infer_types_for(src: &'static str) -> Context {
        let mut parser = Parser::from(src);
        let file = parser
            .parse_file()
            .inspect_err(|e| eprintln!("{e:?}"))
            .unwrap()
            .into();
        let scope = Rc::new(RefCell::new(find_use_idents(&file)));
        infer_types_for_file(&file, scope.clone());
        Context::new(scope)
    }

    #[test]
    fn var_inside_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){var test=true}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let typ = function_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }

    #[test]
    fn short_var_decl_inside_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){test:=true}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let typ = function_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }

    #[test]
    fn short_var_decl_inside_if_body_in_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){if true{test:=true}}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let mut if_context = function_context.next_scope().unwrap();
        let typ = if_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }

    #[test]
    fn short_var_decl_inside_if_init_and_body_in_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){if ok:=true; ok{test:=true}}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let mut init_context = function_context.next_scope().unwrap();
        let typ = init_context.get_local_variable("ok").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool));
        let mut if_context = init_context.next_scope().unwrap();
        let typ = if_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }
}
