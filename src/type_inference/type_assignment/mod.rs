pub mod expressions;
pub mod statements;
pub mod types;

use core::fmt::Debug;
use std::collections::HashMap;

use expressions::infer_types_in_expression;
use statements::infer_types_in_block_statement;
use types::{infer_types_in_function_type, infer_types_in_type};

use crate::{
    ast::{ConstSpec, Decl, Declaration, Expression, File, FuncDecl, Package, Spec, TypeSpec},
    type_inference::{Context, GoType, ScopeKind},
};

use super::{infer_type_for_call, infer_type_for_expression};

pub fn infer_types(program: &HashMap<String, Package>, context: &mut Context) {
    for package in program.values() {
        infer_types_in_package(package, &mut context.next_scope().unwrap());
    }
}

fn infer_types_in_package(package: &Package, context: &mut Context) {
    for file in &package.files {
        infer_types_for_file(file, &mut context.next_scope().unwrap());
    }
}

pub fn infer_types_for_file(ast: &File, context: &mut Context) {
    for decl in &ast.decl {
        match decl {
            Declaration::Function(func_decl) => infer_types_for_func_decl(func_decl, context),
            Declaration::Type(decl) => infer_types_in_type_decl(decl, context),
            Declaration::Const(decl) => infer_types_for_const_decl(decl, context),
            Declaration::Variable(decl) => infer_types_for_decl(decl, context),
        }
    }
}

fn infer_types_for_decl<S: Spec + Debug>(decl: &Decl<S>, context: &mut Context) {
    for spec in &decl.specs {
        infer_types_for_spec(spec, context);
    }
}

fn infer_types_for_spec<S: Spec + Debug>(spec: &S, context: &mut Context) {
    //    eprintln!("variables: {:?}", context.scope.borrow().package);
    //    eprintln!("variables: {:?}", context.scope.borrow().variables);
    //    eprintln!("got variables: {:?}", spec.names());
    if let Some(typ) = spec.typ() {
        infer_types_in_type(typ, context);
    }
    for value in spec.values() {
        infer_types_in_expression(value, context);
    }

    if spec.names().len() == spec.values().len() {
        for (name, value) in spec.names().iter().zip(spec.values()) {
            if context
                .get_local_variable(&name.name)
                .unwrap_or_default()
                .is_unknown()
            {
                context
                    .set_local_variable(name.as_str(), infer_type_for_expression(value, context).0);
            };
        }
    } else if let [value] = spec.values().as_slice() {
        match value {
            Expression::Call(call) => {
                let typ = infer_type_for_call(call, context);
                // If this doesn't return a list then something has gone wrong and we just do nothing.
                if let GoType::List(list) = typ.0 {
                    for (name, value) in spec.names().iter().zip(list) {
                        if context.get_local_variable(&name.name).unwrap().is_unknown() {
                            context.set_local_variable(name.as_str(), value.into());
                        };
                    }
                }
            }
            Expression::TypeAssert(type_assertion) => {
                context.set_local_variable(
                    spec.names()[0].as_str(),
                    type_assertion.right.clone().into(),
                );
                context.set_local_variable(spec.names()[1].as_str(), GoType::bool());
            }
            _ => {}
        }
    } else if spec.values().is_empty() {
        // Nothing to do, we must assume that the variables have declared their types.
    } else {
        todo![
            "Cannot yet infer types for functions with multiple return types or type assertions, got declaration {spec:?}"
        ]
    }
}

fn infer_types_for_func_decl(func_decl: &FuncDecl, context: &mut Context) {
    let mut context = context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::FunctionDecl);
    eprintln!("Infering types for {}", func_decl.name.as_str());
    infer_types_in_function_type(&func_decl.typ, &mut context);
    if let Some(body) = &func_decl.body {
        infer_types_in_block_statement(body, &mut context);
    }
}

fn infer_types_in_type_decl(decl: &Decl<TypeSpec>, context: &mut Context) {
    for spec in &decl.specs {
        let mut context = if !spec.params.is_empty() {
            let context = context.next_scope().unwrap();
            assert_eq!(context.scope.borrow().kind, ScopeKind::Type);
            context
        } else {
            context.clone()
        };
        infer_types_in_type(&spec.typ, &mut context);
    }
}

/// This just exists to check for IOTA generators and handles them separatelyy otherwise passes to the normal `infer_types_for_decl` function.
fn infer_types_for_const_decl(decl: &Decl<ConstSpec>, context: &mut Context) {
    if is_iota_generator(decl, context) {
        let typ = decl.specs[0]
            .typ
            .as_ref()
            .map(|t| t.clone().into())
            .unwrap_or_else(|| infer_type_for_expression(&decl.specs[0].values[0], context).0);
        for spec in &decl.specs {
            for name in &spec.name {
                context.set_local_variable(name.as_str(), typ.clone());
            }
        }
    } else {
        infer_types_for_decl(decl, context)
    }
}

pub fn is_iota_generator(decl: &Decl<ConstSpec>, _context: &mut Context) -> bool {
    if !decl
        .specs
        .first()
        .is_some_and(|spec| spec.values.len() == 1)
    {
        return false;
    }
    if decl.specs.len() == 1 || !decl.specs.iter().skip(1).all(|spec| spec.values.is_empty()) {
        return false;
    }
    // We could maybe be checking here more but further checks are complex and likely redundant.
    // TODO Do more checks
    true
}

#[cfg(test)]
mod test {
    use std::{assert_matches, cell::RefCell, rc::Rc};

    use gosyn::Parser;

    use crate::{
        ast::{NameType, Type},
        type_inference::{
            BasicType, Context, GoType, Scope, scope_resolution::find_idents_in_file,
        },
    };

    use super::infer_types_for_file;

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
    fn var_with_type_and_no_value_is_has_correct_type() {
        let mut context = infer_types_for("package main\nvar test int");
        let file_context = context.next_scope().unwrap();
        let typ = file_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "int")
    }

    #[test]
    fn var_inside_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){var test=true}");
        let mut file_context = context.next_scope().unwrap();
        let function_context = file_context.next_scope().unwrap();
        let typ = function_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }

    #[test]
    fn short_var_decl_inside_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){test:=true}");
        let mut file_context = context.next_scope().unwrap();
        let function_context = file_context.next_scope().unwrap();
        let typ = function_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }

    #[test]
    fn short_var_decl_inside_if_body_in_function_is_infered_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){if true{test:=true}}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let mut if_context = function_context.next_scope().unwrap();
        assert!(if_context.get_variable_or("test").is_none());
        let if_block_context = if_context.next_scope().unwrap();
        let typ = if_block_context.get_local_variable("test").unwrap();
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
        let if_context = init_context.next_scope().unwrap();
        let typ = if_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Bool))
    }

    #[test]
    fn multi_decl_inside_range_statement_for_map_in_function_is_infered_as_correctly() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test_map = map[string]bool{}\nfor key, val := range test_map{}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let key_type = for_context.get_local_variable("key").unwrap();
        assert_matches!(
            key_type,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "string"
        );
        let val_type = for_context.get_local_variable("val").unwrap();
        assert_matches!(val_type,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "bool"
        );
    }

    #[test]
    fn multi_decl_inside_range_statement_for_array_in_function_is_infered_as_correctly() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test_array = [2]bool{}\nfor i, val := range test_array{}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let i_type = for_context.get_local_variable("i").unwrap();
        assert_matches!(i_type, GoType::Basic(BasicType::Int));
        let val_type = for_context.get_local_variable("val").unwrap();
        assert_matches!(val_type,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "bool"
        );
    }

    #[test]
    fn single_decl_inside_range_statement_for_array_in_function_is_infered_as_correctly() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test_array = [2]bool{}\nfor i := range test_array{}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let i_type = for_context.get_local_variable("i").unwrap();
        assert_matches!(i_type, GoType::Basic(BasicType::Int));
    }

    #[test]
    fn multi_decl_inside_range_statement_for_slice_in_function_is_infered_as_correctly() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test_slice = []bool{}\nfor i, val := range test_slice{}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let i_type = for_context.get_local_variable("i").unwrap();
        assert_matches!(i_type, GoType::Basic(BasicType::Int));
        let val_type = for_context.get_local_variable("val").unwrap();
        assert_matches!(val_type,
            GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "bool"
        );
    }

    #[test]
    fn single_decl_inside_range_statement_for_slice_in_function_is_infered_as_correctly() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test_slice = []bool{}\nfor i := range test_slice{}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let i_type = for_context.get_local_variable("i").unwrap();
        assert_matches!(i_type, GoType::Basic(BasicType::Int));
    }

    #[test]
    fn single_decl_inside_range_statement_for_integer_in_function_is_infered_as_correctly() {
        let mut context = infer_types_for("package main\nfunc fun(){for i := range 5{}}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let i_type = for_context.get_local_variable("i").unwrap();
        assert_matches!(i_type, GoType::Basic(BasicType::Int));
    }

    #[test]
    fn variables_in_if_statement_in_range_statement_in_function_are_infered() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test_map = map[string]bool{}\nfor key, val := range test_map{if true{if_var:=true}}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let mut for_context = function_context.next_scope().unwrap();
        let mut if_context = for_context.next_scope().unwrap();
        assert!(if_context.get_local_variable("if_var").is_none());
        let if_block_context = if_context.next_scope().unwrap();
        let if_var_type = if_block_context.get_local_variable("if_var").unwrap();
        assert_matches!(if_var_type, GoType::Basic(BasicType::Bool));
    }

    #[test]
    fn variables_in_if_statement_in_range_statement_in_function_that_takes_func_parameter_are_infered()
     {
        let mut context = infer_types_for(
            "package main\nfunc fun(arg func()){var test_map = map[string]bool{}\nfor key, val := range test_map{if true{if_var:=true}}}",
        );
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let mut _func_arg_context = function_context.next_scope().unwrap();
        let mut for_context = function_context.next_scope().unwrap();
        let mut if_context = for_context.next_scope().unwrap();
        assert!(if_context.get_variable_or("if_var").is_none());
        let if_block_context = if_context.next_scope().unwrap();
        let if_var_type = if_block_context.get_local_variable("if_var").unwrap();
        assert_matches!(if_var_type, GoType::Basic(BasicType::Bool));
    }

    #[test]
    fn init_in_full_for_statement_is_infered() {
        let mut context = infer_types_for("package main\nfunc fun(){for i := 0;i<10;i++{}}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let for_context = function_context.next_scope().unwrap();
        let i_type = for_context.get_local_variable("i").unwrap();
        assert_matches!(i_type, GoType::Basic(BasicType::Int));
    }

    #[test]
    fn variable_in_function_literal_in_function_is_infered() {
        let mut context =
            infer_types_for("package main\nfunc fun(){var inner_fun=func(){test:=4}}");
        let mut file_context = context.next_scope().unwrap();
        let mut function_context = file_context.next_scope().unwrap();
        let inner_function_context = function_context.next_scope().unwrap();
        let typ = inner_function_context.get_local_variable("test").unwrap();
        assert_matches!(typ, GoType::Basic(BasicType::Int));
    }

    #[test]
    fn variables_in_decled_from_one_call_expression_are_infered() {
        let mut context = infer_types_for(
            "package main\nfunc long_return()(string,int,bool){return \"hello\", 8, true}\nfunc fun(){var name, age, cool=long_return()}",
        );
        let mut file_context = context.next_scope().unwrap();
        let _ = file_context.next_scope().unwrap();
        let function_context = file_context.next_scope().unwrap();
        let name_type = function_context.get_local_variable("name").unwrap();
        assert_matches!(name_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "string");
        let age_type = function_context.get_local_variable("age").unwrap();
        assert_matches!(age_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "int");
        let cool_type = function_context.get_local_variable("cool").unwrap();
        assert_matches!(cool_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "bool");
    }

    #[test]
    fn one_variable_in_decled_from_type_assertion_is_infered() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test any=\"hello\"\nname :=test.(string)}",
        );
        let mut file_context = context.next_scope().unwrap();
        let function_context = file_context.next_scope().unwrap();
        let name_type = function_context.get_local_variable("name").unwrap();
        assert_matches!(name_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "string");
    }

    #[test]
    fn two_variables_in_decled_from_type_assertion_are_infered() {
        let mut context = infer_types_for(
            "package main\nfunc fun(){var test any=\"hello\"\nname, ok:=test.(string)}",
        );
        let mut file_context = context.next_scope().unwrap();
        let function_context = file_context.next_scope().unwrap();
        let name_type = function_context.get_local_variable("name").unwrap();
        assert_matches!(name_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "string");
        let ok_type = function_context.get_local_variable("ok").unwrap();
        assert_matches!(ok_type, GoType::Basic(BasicType::Bool));
    }

    #[test]
    fn consts_in_iota_generator_decled_are_infered() {
        let mut context = infer_types_for(
            "package main\ntype day int\nconst (\nmonday day=iota\ntuesday\nwednesday\n)",
        );
        let file_context = context.next_scope().unwrap();
        let monday_type = file_context.get_local_variable("monday").unwrap();
        assert_matches!(monday_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "day");
        let tuesday_type = file_context.get_local_variable("tuesday").unwrap();
        assert_matches!(tuesday_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "day");
        let wednesday_type = file_context.get_local_variable("wednesday").unwrap();
        assert_matches!(wednesday_type, GoType::Declared(Type::Name(NameType::Ident(name))) if name.as_str() == "day");
    }
}
