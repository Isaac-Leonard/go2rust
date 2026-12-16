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

use super::{BasicType, infer_type_for_call, infer_type_for_expression};

pub fn infer_types(program: &HashMap<String, Package>, context: &mut Context) {
    for (_path, package) in program {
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
                    type_assertion.right.as_deref().unwrap().clone().into(),
                );
                context.set_local_variable(spec.names()[1].as_str(), GoType::bool());
            }
            _ => {}
        }
    } else if spec.values().len() == 0 {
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
    if !decl.specs[0].values.len() == 1 {
        return false;
    }
    if decl.specs.len() == 1 || !decl.specs.iter().skip(1).all(|spec| spec.values.is_empty()) {
        return false;
    }
    // We could maybe be checking here more but further checks are complex and likely redundant.
    // TODO Do more checks
    true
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
            DeclStmt::Type(decl) => infer_types_in_type_decl(decl, context),
            DeclStmt::Const(decl) => infer_types_for_decl(decl, context),
            DeclStmt::Variable(decl) => infer_types_for_decl(decl, context),
        },
        Statement::ShortVarDecl(short_var_decl) => infer_types_for_spec(short_var_decl, context),
        Statement::Empty(_) | Statement::Branch(_) => {}
    }
}

fn infer_types_in_block_statement(block: &BlockStmt, context: &mut Context) {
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
        let mut context = context.next_scope().unwrap();
        for exp in &clause.list {
            infer_types_in_expression(exp, &mut context);
        }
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
        eprintln!("here: {clause:?}");
        let mut context = context.next_scope().unwrap();
        for typ in &clause.list {
            // Note We don't need to do anything here with the possible variable declaration in the type guard as it is done during the scope resolution phase as all of the types are declared outright.
            infer_types_in_type(typ, &mut context);
        }
        for stmt in &clause.body {
            infer_types_in_stmt(stmt, &mut context);
        }
    }
}

fn infer_types_in_select_statement(select_stmt: &SelectStmt, context: &mut Context) {
    for clause in &select_stmt.body.body {
        let mut context = context.next_scope().unwrap();
        for stmt in &clause.body {
            infer_types_in_stmt(stmt, &mut context);
        }
        if let Some(comm) = &clause.comm {
            infer_types_in_stmt(comm, &mut context);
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
            GoType::Function(func_type) => todo!(),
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
    infer_types_in_block_statement(&if_stmt.body, &mut context.next_scope().unwrap());
    if let Some(else_) = if_stmt.else_.as_deref() {
        infer_types_in_stmt(else_, &mut context);
    }
}

fn infer_types_in_expression(expr: &Expression, context: &mut Context) {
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

fn infer_types_in_call(call: &crate::ast::Call, context: &mut Context) {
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

fn infer_types_in_type(typ: &Type, context: &mut Context) {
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

fn infer_types_in_function_type(func: &FuncType, context: &mut Context) {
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
fn resolve_to_base_type(typ: GoType, context: Context) -> (GoType, Context) {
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

#[cfg(test)]
mod test {
    use std::{assert_matches, cell::RefCell, rc::Rc};

    use gosyn::Parser;

    use crate::{
        ast::{NameType, Type},
        type_inference::{BasicType, Context, GoType, Scope, find_idents_in_file},
    };

    use crate::type_inference::infer_types_for_file;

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
