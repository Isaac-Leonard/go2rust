use std::cell::RefMut;

use gosyn::token::Operator;

use crate::ast::{
    BlockStmt, Call, DeclStmt, Declaration, Element, Expression, Field, File, FuncType, Ident,
    InterfaceElem, KeyedElement, LiteralValue, NameType, ParameterSpec, Statement, SwitchStmt,
    Type, TypeElem, TypeTerm, UnderLyingType,
};

use super::{GoType, Scope, ScopeKind};

pub fn find_use_idents(ast: &File) -> Scope {
    // TODO Have this be an over arching scope for all files and have proper package scopes.
    let mut top_scope = Scope::new_universe();
    let mut scope = top_scope.new_package_scope(ast.pkg_name.as_str());
    for decl in &ast.decl {
        match decl {
            Declaration::Type(decl) => add_type_decl_to_scope(decl, &mut scope),
            Declaration::Const(constants) => add_const_decl_to_scope(constants, &mut scope),
            Declaration::Variable(variables) => add_variable_decl_to_scope(variables, &mut scope),
            Declaration::Function(func_decl) => {
                scope.add_variable(
                    func_decl.name.name.clone(),
                    GoType::Function(func_decl.typ.clone()),
                    // We treat function declarations as constants for now.
                    true,
                );
                let mut sub_scope = get_scope_for_function_type(
                    &func_decl.typ,
                    ScopeKind::FunctionDecl,
                    &mut scope,
                );
                if let Some(recv) = &func_decl.recv {
                    // There can only be one reciever but just to be safe we do this properly
                    for param in recv {
                        find_scopes_in_type(&param.typ, &mut sub_scope);
                        let typ = GoType::Declared(param.typ.clone());
                        for name in &param.identifiers {
                            sub_scope.add_variable(name.name.clone(), typ.clone(), false);
                        }
                    }
                }
                if let Some(body) = &func_decl.body {
                    find_idents_in_block(body, &mut sub_scope)
                }
            }
        }
    }
    // We need to end the borrow before returning the top level program scope.
    drop(scope);

    top_scope
}

fn find_idents_in_statement(statement: &Statement, scope: &mut Scope) {
    match statement {
        Statement::Go(go) => find_idents_in_call(&go.call, scope),
        Statement::If(if_stmt) => {
            // TODO Make a new scope regardless of the init statement.
            let mut scope = scope.new_sub_scope(ScopeKind::If);
            if let Some(init) = &if_stmt.init {
                find_idents_in_statement(init, &mut scope);
            };
            find_idents_in_expression(&if_stmt.cond, &mut scope);
            let mut if_scope = scope.new_sub_scope(ScopeKind::Block);
            find_idents_in_block(&if_stmt.body, &mut if_scope);
            drop(if_scope);
            if let Some(else_stmt) = &if_stmt.else_ {
                // We don't create a separate scope here because one will be created already as the else statement must be an if statement or a block.
                find_idents_in_statement(else_stmt, &mut scope);
            }
        }
        Statement::For(for_stmt) => {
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
        Statement::Send(send_stmt) => find_idents_in_expression(&send_stmt.value, scope),
        Statement::Expr(expr_stmt) => find_idents_in_expression(&expr_stmt.expr, scope),
        Statement::Defer(defer_stmt) => find_idents_in_call(&defer_stmt.call, scope),
        Statement::Block(block_stmt) => {
            let mut sub_scope = scope.new_sub_scope(ScopeKind::Block);
            for stmt in &block_stmt.list {
                find_idents_in_statement(stmt, &mut sub_scope);
            }
        }
        Statement::Range(range_stmt) => {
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
        Statement::Switch(SwitchStmt::Expr(switch)) => {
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
                let mut clause_scope = scope.new_sub_scope(ScopeKind::Block);
                for stmt in &clause.body {
                    find_idents_in_statement(stmt, &mut clause_scope)
                }
            }
        }
        Statement::Switch(SwitchStmt::Type(switch)) => {
            let mut scope = scope.new_sub_scope(ScopeKind::TypeSwitch);
            if let Some(init) = switch.init.as_deref() {
                find_idents_in_statement(init, &mut scope);
            }
            find_idents_in_expression(&switch.tag, &mut scope);
            for clause in &switch.block.body {
                for typ in &clause.list {
                    find_scopes_in_type(typ, &mut scope);
                }
                let mut clause_scope = scope.new_sub_scope(ScopeKind::Block);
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
        Statement::Select(select_stmt) => {
            // TODO Add top level scope for select statements.
            for clause in &select_stmt.body.body {
                let mut scope = scope.new_sub_scope(ScopeKind::Block);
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

fn add_variable_decl_to_scope(decl: &crate::ast::Decl<crate::ast::VarSpec>, scope: &mut Scope) {
    for variables in &decl.specs {
        let typ = if let Some(typ) = &variables.typ {
            find_scopes_in_type(typ, scope);
            typ.clone().into()
        } else {
            GoType::Unknown
        };

        for name in &variables.name {
            scope.add_variable(name.name.clone(), typ.clone(), false);
        }

        for value in &variables.values {
            find_idents_in_expression(value, scope);
        }
    }
}

fn add_const_decl_to_scope(decl: &crate::ast::Decl<crate::ast::ConstSpec>, scope: &mut Scope) {
    for constant in &decl.specs {
        let typ = if let Some(typ) = &constant.typ {
            typ.clone().into()
        } else {
            GoType::Unknown
        };

        for name in &constant.name {
            scope.add_variable(name.name.clone(), typ.clone(), false);
        }
    }
}

fn add_type_decl_to_scope(decl: &crate::ast::Decl<crate::ast::TypeSpec>, scope: &mut Scope) {
    for spec in &decl.specs {
        find_scopes_in_type(&spec.typ, scope);
        scope.add_type(spec.name.name.clone(), spec.typ.clone());
        if let Type::Name(NameType::Ident(name)) = &spec.typ
            && !spec.alias
        {
            let name = spec.name.as_str();
            let input = spec.typ.clone();
            let func_type = FuncType {
                typ_params: vec![],
                params: vec![ParameterSpec {
                    identifiers: vec![],
                    typ: input,
                    variadic: false,
                }],
                result: vec![ParameterSpec {
                    identifiers: vec![],
                    typ: Type::Name(NameType::Ident(Ident {
                        name: name.to_string(),
                    })),
                    variadic: false,
                }],
            };
            scope.add_variable(name.to_string(), GoType::Function(func_type), true);
        }
    }
}

fn find_idents_in_block(block: &BlockStmt, scope: &mut Scope) {
    for statement in &block.list {
        find_idents_in_statement(statement, scope);
    }
}

fn find_idents_in_expression(exp: &Expression, scope: &mut Scope) {
    match exp {
        Expression::Index(index) => {
            find_idents_in_expression(&index.left, scope);
            find_idents_in_expression(&index.index, scope);
        }
        Expression::Operation(op) => {
            find_idents_in_expression(&op.x, scope);
            if let Some(right) = &op.y {
                find_idents_in_expression(right, scope);
            } else {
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
        Expression::FuncLit(func_lit) => {
            let mut scope =
                get_scope_for_function_type(&func_lit.typ, ScopeKind::FunctionLit, scope);
            find_idents_in_block(&func_lit.body, &mut scope);
        }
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
            find_scopes_in_literal_value(&composite_lit.val, scope)
        }
        Expression::Type(typ) => find_scopes_in_type(typ, scope),
        Expression::Ident(_) | Expression::BasicLit(_) => {}
    }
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

fn find_scopes_in_type(typ: &Type, scope: &mut Scope) {
    match typ {
        Type::Map(map_type) => {
            find_scopes_in_type(&map_type.key, scope);
            find_scopes_in_type(&map_type.val, scope)
        }
        Type::Array(array_type) => find_scopes_in_type(&array_type.typ, scope),
        Type::Slice(slice_type) => find_scopes_in_type(&slice_type.typ, scope),
        Type::Channel(channel_type) => find_scopes_in_type(&channel_type.typ, scope),
        Type::Pointer(pointer_type) => find_scopes_in_type(&pointer_type.typ, scope),
        Type::Paren(typ) => find_scopes_in_type(&typ.typ, scope),
        Type::Name(_name_type) => {}
        Type::Instantiated(instantiated_type) => {
            for typ in &instantiated_type.arguments {
                find_scopes_in_type(typ, scope)
            }
        }
        Type::Struct(struct_type) => {
            for field in &struct_type.fields {
                if let Field::Named(named_field) = &field.field {
                    find_scopes_in_type(&named_field.typ, scope)
                }
            }
        }
        Type::Interface(interface_type) => {
            for element in &interface_type.elements {
                match element {
                    InterfaceElem::Method(method_elem) => {
                        let _ = get_scope_for_function_type(
                            &method_elem.typ,
                            ScopeKind::InterfaceMethod,
                            scope,
                        );
                    }
                    InterfaceElem::Type(type_elem) => find_scopes_in_type_elem(type_elem, scope),
                }
            }
        }
        Type::Function(func_type) => {
            let _ = get_scope_for_function_type(func_type, ScopeKind::Type, scope);
        }
    }
}

fn find_scopes_in_type_elem(type_elem: &TypeElem, scope: &mut Scope) {
    type_elem.types.iter().for_each(|term| match term {
        TypeTerm::Type(typ) | TypeTerm::UnderLyingType(UnderLyingType { typ }) => {
            find_scopes_in_type(typ, scope)
        }
    })
}

fn get_scope_for_function_type<'a>(
    func_type: &FuncType,
    scope_kind: ScopeKind,
    scope: &'a mut Scope,
) -> RefMut<'a, Scope> {
    let mut scope = scope.new_sub_scope(scope_kind);
    for type_param in &func_type.typ_params {
        let typ = GoType::TypeParam(type_param.constraint.clone());
        find_scopes_in_type_elem(&type_param.constraint, &mut scope);
        for name in &type_param.name {
            scope.add_type(name.name.clone(), typ.clone());
        }
    }

    for param in &func_type.params {
        find_scopes_in_type(&param.typ, &mut scope);
        let typ = GoType::Declared(param.typ.clone());
        for name in &param.identifiers {
            scope.add_variable(name.name.clone(), typ.clone(), false);
        }
    }

    for param in &func_type.result {
        find_scopes_in_type(&param.typ, &mut scope);
        let typ = GoType::Declared(param.typ.clone());
        for name in &param.identifiers {
            scope.add_variable(name.name.clone(), typ.clone(), false);
        }
    }

    scope
}

pub fn find_idents_in_call(call: &Call, scope: &mut Scope) {
    find_idents_in_expression(&call.func, scope);
    for arg in &call.args {
        find_idents_in_expression(arg, scope);
    }
}

#[cfg(test)]
pub mod test {
    use std::assert_matches;

    use gosyn::Parser;

    use crate::{
        ast::{NameType, Type},
        type_inference::{GoType, Scope, find_use_idents},
    };

    fn get_scope_for(src: &'static str) -> Scope {
        let mut parser = Parser::from(src);
        let file = parser
            .parse_file()
            .inspect_err(|e| eprintln!("{e:?}"))
            .unwrap()
            .into();

        find_use_idents(&file)
    }

    #[test]
    fn empty_file_produces_universe_with_one_empty_subscope() {
        let scope = get_scope_for("package main");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_one_nonalias_type_decl() {
        let scope = get_scope_for("package main\ntype id int");
        assert_eq!(scope.sub_scopes.len(), 1);
        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.types.len(), 1);
        assert_matches!(
            file_scope.get_type("id").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str()=="int"        );
        assert_eq!(file_scope.variables.len(), 1);
        assert_eq!(file_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_two_nonalias_type_decls() {
        let scope = get_scope_for("package main\ntype id int\ntype test string");
        assert_eq!(scope.sub_scopes.len(), 1);
        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.types.len(), 2);
        assert_matches!(
            file_scope.get_type("id").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str()=="int"
        );

        assert_matches!(
            file_scope.get_type("test").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str()=="string"
        );
        assert_eq!(file_scope.variables.len(), 2);
        assert_eq!(file_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_two_alias_type_decls() {
        let scope = get_scope_for("package main\ntype id = int\ntype test = string");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 2);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_type("id").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str()=="int"
        );

        assert_matches!(
            scope.sub_scopes[0].borrow().get_type("test").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str()=="string"
        );
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_one_var_decl() {
        let scope = get_scope_for("package main\nvar id = 10");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            &scope.sub_scopes[0].borrow().get_variable("id").unwrap(),
            GoType::Unknown
        );
        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_one_const_decl() {
        let scope = get_scope_for("package main\nconst id = 10");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            &scope.sub_scopes[0].borrow().get_variable("id").unwrap(),
            GoType::Unknown
        );
        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_type_decl_with_two_arguments() {
        let scope = get_scope_for("package main\ntype fun func(first, last name) int");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_type("fun").unwrap(),
            GoType::Declared(Type::Function(_))
        );

        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        // the function type has 2 arguments and no names in the return type.
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            2
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_type_decl_with_named_result() {
        let scope = get_scope_for("package main\ntype fun func(name) (age int)");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_type("fun").unwrap(),
            GoType::Declared(Type::Function(_))
        );

        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        // the function type does not have named arguments but has one named result.
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_decl_with_named_arguments_and_named_result() {
        let scope = get_scope_for("package main\nfunc test (first, last name) (age int)");
        assert_eq!(scope.sub_scopes.len(), 1);
        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.types.len(), 0);
        assert_eq!(file_scope.variables.len(), 1);
        assert_matches!(
            file_scope.get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(file_scope.sub_scopes.len(), 1);

        let func_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(func_scope.types.len(), 0);
        // 2 named params + 1 named result
        assert_eq!(func_scope.variables.len(), 3);
        assert_eq!(func_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_type_params() {
        let scope = get_scope_for("package main\nfunc test[a, b any](first a, last b) (int){}");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            2
        );
        assert_matches!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .get_type("a")
                .unwrap(),
            GoType::TypeParam(_)
        );
        assert_matches!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .get_type("b")
                .unwrap(),
            GoType::TypeParam(_)
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            2
        );
        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0].borrow().get_variable("first").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "a"
        );
        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0].borrow().get_variable("last").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "b"
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_decl_with_named_receiver() {
        let scope = get_scope_for("package main\nfunc(o *obj) test (){}");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        // One named receiver
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_decl_with_short_decl_variables() {
        let scope = get_scope_for("package main\nfunc test(){\nhello:=\"world\"}");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );
        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .get_variable("hello")
                .unwrap(),
            GoType::Unknown
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_decl_with_var_decl_variables() {
        let scope = get_scope_for("package main\nfunc test(){\nvar hello = \"world\"}");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );
        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .get_variable("hello")
                .unwrap(),
            GoType::Unknown
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_decl_with_type_decl() {
        let scope = get_scope_for("package main\nfunc test(){\ntype name string}");
        assert_eq!(scope.sub_scopes.len(), 1);
        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.types.len(), 0);
        assert_eq!(file_scope.variables.len(), 1);
        assert_matches!(
            file_scope.get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(file_scope.sub_scopes.len(), 1);

        let func_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(func_scope.types.len(), 1);
        assert_matches!(
            func_scope.get_type("name").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(func_scope.variables.len(), 1);

        assert_eq!(func_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_const_decl() {
        let scope = get_scope_for("package main\nfunc test(){\nconst hello = \"world\"}");
        assert_eq!(scope.sub_scopes.len(), 1);
        assert_eq!(scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_matches!(
            scope.sub_scopes[0].borrow().get_variable("test").unwrap(),
            GoType::Function(_)
        );

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );
        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .get_variable("hello")
                .unwrap(),
            GoType::Unknown
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_with_simple_if_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nif true {}}");
        assert_eq!(scope.sub_scopes.len(), 1);

        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.sub_scopes.len(), 1);

        let function_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        let if_scope = function_scope.sub_scopes[0].borrow();
        assert_eq!(if_scope.types.len(), 0);
        assert_eq!(if_scope.variables.len(), 0);

        assert_eq!(if_scope.sub_scopes.len(), 1);

        let if_block_scope = if_scope.sub_scopes[0].borrow();
        assert_eq!(if_block_scope.types.len(), 0);
        assert_eq!(if_block_scope.variables.len(), 0);
    }

    #[test]
    fn file_with_function_with_if_statement_with_init() {
        let scope = get_scope_for("package main\nfunc test(){\nif ok:=check(); ok {}}");
        assert_eq!(scope.sub_scopes.len(), 1);

        let file_scope = scope.sub_scopes[0].borrow();

        assert_eq!(file_scope.sub_scopes.len(), 1);

        let function_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);
        assert_eq!(function_scope.sub_scopes.len(), 1);

        let if_scope = function_scope.sub_scopes[0].borrow();
        assert_eq!(if_scope.types.len(), 0);
        assert_eq!(if_scope.variables.len(), 1);
        assert_eq!(if_scope.sub_scopes.len(), 1);

        let if_block_scope = if_scope.sub_scopes[0].borrow();
        assert_eq!(if_block_scope.types.len(), 0);
        assert_eq!(if_block_scope.variables.len(), 0);

        assert_eq!(if_block_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_if_statement_with_else() {
        let scope = get_scope_for("package main\nfunc test(){\nif true {} else {};}");
        assert_eq!(scope.sub_scopes.len(), 1);

        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.sub_scopes.len(), 1);

        let function_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);
        assert_eq!(function_scope.sub_scopes.len(), 1);

        let if_scope = function_scope.sub_scopes[0].borrow();
        assert_eq!(if_scope.types.len(), 0);
        assert_eq!(if_scope.variables.len(), 0);
        assert_eq!(if_scope.sub_scopes.len(), 2);

        let if_block_scope = if_scope.sub_scopes[0].borrow();
        assert_eq!(if_block_scope.types.len(), 0);
        assert_eq!(if_block_scope.variables.len(), 0);
        assert_eq!(if_block_scope.sub_scopes.len(), 0);

        let if_else_scope = if_scope.sub_scopes[0].borrow();
        assert_eq!(if_else_scope.types.len(), 0);
        assert_eq!(if_else_scope.variables.len(), 0);
        assert_eq!(if_else_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_if_statement_with_if_else() {
        let scope =
            get_scope_for("package main\nfunc test(){\nif true {} else if false {} else {};}");
        assert_eq!(scope.sub_scopes.len(), 1);

        let file_scope = scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.sub_scopes.len(), 1);

        let function_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);
        assert_eq!(function_scope.sub_scopes.len(), 1);

        let if_scope = function_scope.sub_scopes[0].borrow();
        assert_eq!(if_scope.types.len(), 0);
        assert_eq!(if_scope.variables.len(), 0);
        assert_eq!(if_scope.sub_scopes.len(), 2);

        let if_block_scope = if_scope.sub_scopes[0].borrow();
        assert_eq!(if_block_scope.types.len(), 0);
        assert_eq!(if_block_scope.variables.len(), 0);
        assert_eq!(if_block_scope.sub_scopes.len(), 0);

        let if_else_scope = if_scope.sub_scopes[1].borrow();
        assert_eq!(if_else_scope.types.len(), 0);
        assert_eq!(if_else_scope.variables.len(), 0);
        assert_eq!(if_else_scope.sub_scopes.len(), 2);

        let if_if_block_scope = if_else_scope.sub_scopes[0].borrow();
        assert_eq!(if_if_block_scope.types.len(), 0);
        assert_eq!(if_if_block_scope.variables.len(), 0);
        assert_eq!(if_if_block_scope.sub_scopes.len(), 0);

        let if_if_else_scope = if_else_scope.sub_scopes[1].borrow();
        assert_eq!(if_if_else_scope.types.len(), 0);
        assert_eq!(if_if_else_scope.variables.len(), 0);
        assert_eq!(if_if_else_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_range_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nfor i := range 5 {}}");
        assert_eq!(scope.sub_scopes.len(), 1);

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            1
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_with_empty_for_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nfor {}}");
        assert_eq!(scope.sub_scopes.len(), 1);

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            1
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .variables
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_with_full_for_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nfor i := 0; i<10; i++ {}}");
        assert_eq!(scope.sub_scopes.len(), 1);

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            1
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_with_function_literal() {
        let scope =
            get_scope_for("package main\nfunc test(){\nfun := func(name string) int{return name}}");
        assert_eq!(scope.sub_scopes.len(), 1);

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            1
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0].borrow().sub_scopes[0].borrow().get_variable("name").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_with_function_literal_assigned_after_declaration() {
        let scope = get_scope_for(
            "package main\nfunc test(){\nfun := func(name string) int{return name}\nfun=func(title string)int{3}}",
        );
        assert_eq!(scope.sub_scopes.len(), 1);

        assert_eq!(scope.sub_scopes[0].borrow().sub_scopes.len(), 1);

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            2
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_matches!(
            &scope.sub_scopes[0].borrow().sub_scopes[0].borrow().sub_scopes[0].borrow().get_variable("name").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[0]
                .borrow()
                .sub_scopes
                .len(),
            0
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[1]
                .borrow()
                .types
                .len(),
            0
        );
        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[1]
                .borrow()
                .variables
                .len(),
            1
        );

        assert_matches!(
             &scope.sub_scopes[0].borrow().sub_scopes[0].borrow().sub_scopes[1].borrow().get_variable ("title").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(
            scope.sub_scopes[0].borrow().sub_scopes[0]
                .borrow()
                .sub_scopes[1]
                .borrow()
                .sub_scopes
                .len(),
            0
        );
    }

    #[test]
    fn file_with_function_with_expression_switch_statement() {
        let scope = get_scope_for(
            "package main\nfunc test(){\nswitch x:=true;x{\ncase true:\ncase false:\n}}",
        );
        assert_eq!(scope.sub_scopes.len(), 1);
        let file_scope = &scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.sub_scopes.len(), 1);
        let func_scope = &file_scope.sub_scopes[0].borrow();
        assert_eq!(func_scope.types.len(), 0);
        assert_eq!(func_scope.variables.len(), 0);

        assert_eq!(func_scope.sub_scopes.len(), 1);
        let switch_scope = &func_scope.sub_scopes[0].borrow();
        assert_eq!(switch_scope.types.len(), 0);
        assert_eq!(switch_scope.variables.len(), 1);
        assert_eq!(switch_scope.sub_scopes.len(), 2);

        assert_eq!(switch_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(switch_scope.sub_scopes[0].borrow().variables.len(), 0);
        assert_eq!(switch_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);

        assert_eq!(switch_scope.sub_scopes[1].borrow().types.len(), 0);
        assert_eq!(switch_scope.sub_scopes[1].borrow().variables.len(), 0);
        assert_eq!(switch_scope.sub_scopes[1].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_type_switch_statement() {
        let scope = get_scope_for(
            "package main\nfunc test(){\nswitch x:=thing();v:=x.(type){\ncase string:\ncase int:\n}}",
        );
        assert_eq!(scope.sub_scopes.len(), 1);
        let file_scope = &scope.sub_scopes[0].borrow();
        assert_eq!(file_scope.sub_scopes.len(), 1);
        let func_scope = &file_scope.sub_scopes[0].borrow();
        assert_eq!(func_scope.types.len(), 0);
        assert_eq!(func_scope.variables.len(), 0);

        assert_eq!(func_scope.sub_scopes.len(), 1);
        let switch_scope = &func_scope.sub_scopes[0].borrow();
        assert_eq!(switch_scope.types.len(), 0);
        assert_eq!(switch_scope.variables.len(), 1);
        assert_eq!(switch_scope.sub_scopes.len(), 2);

        assert_eq!(switch_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(switch_scope.sub_scopes[0].borrow().variables.len(), 1);
        assert_eq!(switch_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);

        assert_eq!(switch_scope.sub_scopes[1].borrow().types.len(), 0);
        assert_eq!(switch_scope.sub_scopes[1].borrow().variables.len(), 1);
        assert_eq!(switch_scope.sub_scopes[1].borrow().sub_scopes.len(), 0);
    }
}
