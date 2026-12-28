pub mod expressions;
pub mod statements;
pub mod types;

use std::collections::HashMap;

use expressions::find_idents_in_expression;
use statements::find_idents_in_block;
use types::{find_scopes_in_type, get_scope_for_function_type};

use crate::ast::{
    Declaration, File, FuncDecl, FuncType, Ident, NameType, Package, ParameterSpec, Type,
};

use super::{GoType, Scope, ScopeKind};

pub fn find_scopes_in_program(program: &HashMap<String, Package>, scope: &mut Scope) {
    for package in program.values() {
        find_scopes_in_package(package, &mut scope.new_package_scope(package.name.as_str()));
    }
}

pub fn find_scopes_in_package(package: &Package, scope: &mut Scope) {
    for file in &package.files {
        find_idents_in_file(file, scope)
    }
}

pub fn find_idents_in_file(ast: &File, scope: &mut Scope) {
    let scope = &mut scope.new_sub_scope(ScopeKind::File);

    for decl in &ast.decl {
        match decl {
            Declaration::Type(decl) => add_type_decl_to_scope(decl, scope),
            Declaration::Const(constants) => add_const_decl_to_scope(constants, scope),
            Declaration::Variable(variables) => add_variable_decl_to_scope(variables, scope),
            Declaration::Function(func_decl) => find_idents_in_func_decl(func_decl, scope),
        }
    }
}

fn find_idents_in_func_decl(func_decl: &FuncDecl, scope: &mut Scope) {
    scope.add_variable(
        func_decl.name.name.clone(),
        GoType::Function(func_decl.typ.clone()),
        // We treat function declarations as constants for now.
        true,
    );
    let mut sub_scope = get_scope_for_function_type(&func_decl.typ, ScopeKind::FunctionDecl, scope);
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
        let scope = if !spec.params.is_empty() {
            &mut scope.new_sub_scope(ScopeKind::Type)
        } else {
            // This dereference just lets us use scope multiple times in the loop.
            &mut *scope
        };
        find_scopes_in_type(&spec.typ, scope);
        scope.add_type(spec.name.name.clone(), spec.typ.clone());
        if let Type::Name(NameType::Ident(_name)) = &spec.typ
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

#[cfg(test)]
mod test {
    use std::{assert_matches, cell::Ref};

    use gosyn::Parser;

    use crate::{
        ast::{NameType, Type},
        type_inference::{GoType, Scope, ScopeKind},
    };

    use super::find_idents_in_file;

    fn get_scope_for(src: &'static str) -> Scope {
        let mut parser = Parser::from(src);
        let file = parser
            .parse_file()
            .inspect_err(|e| eprintln!("{e:?}"))
            .unwrap()
            .into();

        let mut scope = Scope::new_universe();
        find_idents_in_file(&file, &mut scope);
        scope
    }

    fn get_and_assert_file_scope(scope: &Scope) -> Ref<'_, Scope> {
        assert_matches!(scope.kind, ScopeKind::Universe);
        assert_eq!(scope.sub_scopes.len(), 1);

        scope.sub_scopes[0].borrow()
    }

    fn get_and_assert_function_scope(file_scope: &Scope) -> Ref<'_, Scope> {
        assert_matches!(file_scope.kind, ScopeKind::File);
        assert_eq!(file_scope.variables.len(), 1);
        assert_eq!(file_scope.types.len(), 0);
        assert_eq!(file_scope.sub_scopes.len(), 1);

        file_scope.sub_scopes[0].borrow()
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
        let file_scope = get_and_assert_file_scope(&scope);
        assert_matches!(file_scope.get_variable("id").unwrap(), GoType::Unknown);
        assert_eq!(file_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_one_const_decl() {
        let scope = get_scope_for("package main\nconst id = 10");
        let file_scope = get_and_assert_file_scope(&scope);
        assert_matches!(file_scope.get_variable("id").unwrap(), GoType::Unknown);
        assert_eq!(file_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_type_decl_with_two_arguments() {
        let scope = get_scope_for("package main\ntype fun func(first, last name) int");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(function_scope.types.len(), 0);
        // the function type has 2 arguments and no names in the return type.
        assert_eq!(function_scope.variables.len(), 2);
        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_type_decl_with_named_result() {
        let scope = get_scope_for("package main\ntype fun func(name) (age int)");
        let file_scope = get_and_assert_file_scope(&scope);
        assert_eq!(file_scope.types.len(), 1);
        assert_eq!(file_scope.variables.len(), 0);
        assert_eq!(file_scope.sub_scopes.len(), 1);

        let function_scope = file_scope.sub_scopes[0].borrow();
        assert_eq!(function_scope.types.len(), 0);
        // the function type does not have named arguments but has one named result.
        assert_eq!(function_scope.variables.len(), 1);
        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_named_arguments_and_named_result() {
        let scope = get_scope_for("package main\nfunc test (first, last name) (age int)");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
        assert_eq!(function_scope.types.len(), 0);
        // 2 named params + 1 named result
        assert_eq!(function_scope.variables.len(), 3);
        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_type_params() {
        let scope = get_scope_for("package main\nfunc test[a, b any](first a, last b) (int){}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 2);
        assert_matches!(function_scope.get_type("a").unwrap(), GoType::TypeParam(_));
        assert_matches!(function_scope.get_type("b").unwrap(), GoType::TypeParam(_));

        assert_eq!(function_scope.variables.len(), 2);
        assert_matches!(
            function_scope.get_variable("first").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "a"
        );
        assert_matches!(
            function_scope.get_variable("last").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "b"
        );

        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_named_receiver() {
        let scope = get_scope_for("package main\nfunc(o *obj) test (){}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);
        // One named receiver
        assert_eq!(function_scope.variables.len(), 1);
        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_short_decl_variables() {
        let scope = get_scope_for("package main\nfunc test(){\nhello:=\"world\"}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);

        assert_eq!(function_scope.variables.len(), 1);
        assert_matches!(
            function_scope.get_variable("hello").unwrap(),
            GoType::Unknown
        );

        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_var_decl_variables() {
        let scope = get_scope_for("package main\nfunc test(){\nvar hello = \"world\"}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
        assert_eq!(function_scope.types.len(), 0);

        assert_eq!(function_scope.variables.len(), 1);
        assert_matches!(
            function_scope.get_variable("hello").unwrap(),
            GoType::Unknown
        );

        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_type_decl() {
        let scope = get_scope_for("package main\nfunc test(){\ntype name string}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
        assert_eq!(function_scope.types.len(), 1);
        assert_matches!(
            function_scope.get_type("name").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(function_scope.variables.len(), 1);

        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_decl_with_const_decl() {
        let scope = get_scope_for("package main\nfunc test(){\nconst hello = \"world\"}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);

        assert_eq!(function_scope.variables.len(), 1);
        assert_matches!(
            function_scope.get_variable("hello").unwrap(),
            GoType::Unknown
        );

        assert_eq!(function_scope.sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_simple_if_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nif true {}}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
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
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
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
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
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
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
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
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        assert_eq!(function_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(function_scope.sub_scopes[0].borrow().variables.len(), 1);

        assert_eq!(function_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_empty_for_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nfor {}}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        assert_eq!(function_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(function_scope.sub_scopes[0].borrow().variables.len(), 0);

        assert_eq!(function_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_full_for_statement() {
        let scope = get_scope_for("package main\nfunc test(){\nfor i := 0; i<10; i++ {}}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        assert_eq!(function_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(function_scope.sub_scopes[0].borrow().variables.len(), 1);

        assert_eq!(function_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_function_literal() {
        let scope =
            get_scope_for("package main\nfunc test(){\nfun := func(name string) int{return name}}");
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 1);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        assert_eq!(function_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(function_scope.sub_scopes[0].borrow().variables.len(), 1);

        assert_matches!(
            function_scope.sub_scopes[0].borrow().get_variable("name").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(function_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_function_literal_assigned_after_declaration() {
        let scope = get_scope_for(
            "package main\nfunc test(){\nfun := func(name string) int{return name}\nfun=func(title string)int{3}}",
        );
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);

        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 1);

        assert_eq!(function_scope.sub_scopes.len(), 2);
        assert_eq!(function_scope.sub_scopes[0].borrow().types.len(), 0);
        assert_eq!(function_scope.sub_scopes[0].borrow().variables.len(), 1);

        assert_matches!(
            function_scope.sub_scopes[0].borrow().get_variable("name").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(function_scope.sub_scopes[0].borrow().sub_scopes.len(), 0);

        assert_eq!(function_scope.sub_scopes[1].borrow().types.len(), 0);
        assert_eq!(function_scope.sub_scopes[1].borrow().variables.len(), 1);

        assert_matches!(
            function_scope.sub_scopes[1].borrow().get_variable ("title").unwrap(),
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.name.as_str() == "string"
        );

        assert_eq!(function_scope.sub_scopes[1].borrow().sub_scopes.len(), 0);
    }

    #[test]
    fn file_with_function_with_expression_switch_statement() {
        let scope = get_scope_for(
            "package main\nfunc test(){\nswitch x:=true;x{\ncase true:\ncase false:\n}}",
        );
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        let switch_scope = &function_scope.sub_scopes[0].borrow();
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
        let file_scope = get_and_assert_file_scope(&scope);
        let function_scope = get_and_assert_function_scope(&file_scope);
        assert_eq!(function_scope.types.len(), 0);
        assert_eq!(function_scope.variables.len(), 0);

        assert_eq!(function_scope.sub_scopes.len(), 1);
        let switch_scope = &function_scope.sub_scopes[0].borrow();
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

    #[test]
    fn file_with_var_decl_with_anon_struct_type() {
        let scope = get_scope_for(
            "package test\nvar modifyEmptyFilesTests = struct {operations func(f *File)}{}",
        );
        let file_scope = get_and_assert_file_scope(&scope);
        assert_eq!(file_scope.sub_scopes.len(), 1);
        let func_type_scope = file_scope.sub_scopes[0].borrow();
    }
}
