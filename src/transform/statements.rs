use gosyn::token::{Keyword, Operator};

use crate::{
    ast::{
        BlockStmt, BranchStmt, DeclStmt, ExprSwitchStmt, Expression, ForStmt, IfStmt, LabeledStmt,
        RangeStmt, ReturnStmt, ShortVarDecl, Statement, SwitchStmt, Type, TypeSwitchStmt,
    },
    global_data::Settings,
    transform::{expressions::convert_call, transform_ident},
    type_inference::{
        BasicType, Context, GoType, ScopeKind, infer_type_for_expression, resolve_to_base_type,
    },
};

use super::{
    context::TransformContext,
    convert_const_decl, convert_type_decl, convert_variable_decl,
    expressions::convert_expr,
    types::{WithExtraTypeDecls, convert_unnamed_type},
};

pub fn convert_stmt(
    stmt: &Statement,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    match stmt {
        Statement::Expr(expr) => convert_expr(&expr.expr, &GoType::Unknown, context, settings),
        Statement::Block(block) => convert_block_stmt(
            block,
            &mut context.next_scope().unwrap(),
            settings,
            transform_context,
        ),
        Statement::Return(ret) => {
            transform_return_statement(ret, context, settings, transform_context)
        }
        Statement::Assign(assign) => {
            let mut extras = vec![];
            let (left, expected_types) = assign
                .left
                .iter()
                .map(|expr| {
                    (
                        convert_expr(expr, &GoType::Unknown, context, settings).add_to(&mut extras),
                        infer_type_for_expression(expr, context),
                    )
                })
                .collect::<(Vec<_>, Vec<_>)>();
            let right = assign
                .right
                .iter()
                .enumerate()
                .map(|(i, expr)| {
                    convert_expr(
                        expr,
                        expected_types
                            .get(i)
                            .map(|x| &x.0)
                            .unwrap_or(&GoType::Unknown),
                        context,
                        settings,
                    )
                    .add_to(&mut extras)
                })
                .collect::<Vec<_>>();
            let left = if left.len() == 1 {
                left[0].clone()
            } else {
                let left = left.join(", ");
                format!("({left})")
            };
            let right = if right.len() == 1 {
                right[0].clone()
            } else {
                let right = right.join(", ");
                format!("({right})")
            };
            let stmt = match assign.op {
                Operator::AndNotAssign => {
                    format!("{left} &= !{right}")
                }
                op => {
                    let op: &str = op.into();
                    format!("{left} {op} {right}")
                }
            };
            WithExtraTypeDecls { extras, typ: stmt }
        }
        Statement::Declaration(decl) => match decl {
            DeclStmt::Type(typ_decl) => convert_type_decl(typ_decl, context, settings),
            DeclStmt::Const(const_decl) => convert_const_decl(const_decl, context, settings),
            DeclStmt::Variable(var_decl) => {
                convert_variable_decl(var_decl, false, context, settings)
            }
        },
        Statement::ShortVarDecl(decl) => convert_short_variable_decl(decl, context, settings),
        Statement::If(if_stmt) => convert_if_stmt(if_stmt, context, settings, transform_context),
        Statement::For(for_stmt) => {
            convert_for_stmt(for_stmt, context, settings, transform_context)
        }
        Statement::Range(range_stmt) => {
            convert_range_stmt(range_stmt, context, settings, transform_context)
        }
        Statement::Empty(_) => WithExtraTypeDecls::single_str("{}"),
        Statement::Branch(branch) => convert_branch_stmt(branch, settings),
        Statement::Switch(switch) => convert_switch(switch, context, settings, transform_context),
        Statement::Defer(defer_stmt) => {
            convert_defer_stmt(defer_stmt, context, settings, transform_context)
        }
        Statement::Go(go_stmt) => convert_go_stmt(go_stmt, context, settings, transform_context),
        Statement::IncDec(inc_dec_stmt) => convert_inc_dec_stmt(inc_dec_stmt, context, settings),
        Statement::Select(select) => {
            transform_select_statement(select, context, settings, transform_context)
        }
        Statement::Send(send_stmt) => {
            let mut extras = vec![];
            let expr = convert_expr(&send_stmt.chan, &GoType::Unknown, context, settings)
                .add_to(&mut extras);
            // TODO Infer type here
            let value = convert_expr(&send_stmt.value, &GoType::Unknown, context, settings)
                .add_to(&mut extras);
            let stmt = format!("{expr}.send({value})");
            WithExtraTypeDecls { typ: stmt, extras }
        }
        Statement::Label(labeled_stmt) => {
            convert_label_stmt(labeled_stmt, context, settings, transform_context)
        }
    }
}

pub fn convert_block_stmt(
    block: &BlockStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let statements = block
        .list
        .iter()
        .map(|stmt| convert_stmt(stmt, context, settings, transform_context).add_to(&mut extras))
        .collect::<Vec<_>>()
        .join(";\n");
    let stmt = format!("{{\n{statements}\n}}");
    WithExtraTypeDecls { extras, typ: stmt }
}

fn convert_switch(
    switch: &SwitchStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    match switch {
        SwitchStmt::Expr(expr_switch) => {
            convert_expr_switch_stmt(expr_switch, context, settings, transform_context)
        }
        SwitchStmt::Type(type_switch) => {
            convert_type_switch_stmt(type_switch, context, settings, transform_context)
        }
    }
}

fn convert_expr_switch_stmt(
    switch: &ExprSwitchStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::ExprSwitch);
    let convert_to_if = switch.tag.is_none()
        || !switch.block.body.iter().all(|case| {
            case.list
                .iter()
                .all(|expr| matches!(expr, Expression::Ident(_) | Expression::BasicLit(_)))
        });
    let init = switch
        .init
        .as_ref()
        .map(|init| convert_stmt(init, context, settings, transform_context).add_to(&mut extras));
    let switch = if convert_to_if {
        let tag = switch
            .tag
            .as_ref()
            .map(|expr| convert_expr(expr, &GoType::Unknown, context, settings).add_to(&mut extras))
            .unwrap_or_else(|| "true".to_string());
        let expected_type = if let Some(tag) = &switch.tag {
            infer_type_for_expression(tag, context).0
        } else {
            GoType::bool()
        };
        let mut cases = vec![];
        for case in &switch.block.body {
            let context = &mut context.next_scope().unwrap();
            assert_eq!(context.scope.borrow().kind, ScopeKind::ExprSwitchBlock);
            let conditions = case
                .list
                .iter()
                .map(|cond| {
                    convert_expr(cond, &expected_type, context, settings).add_to(&mut extras)
                })
                // TODO do we need to set tag once so it's not reevaluated for each condition?
                .map(|cond| format!("({cond}) == {tag}"))
                .collect::<Vec<_>>()
                .join(" || ");
            let block = case
                .body
                .iter()
                .map(|stmt| {
                    convert_stmt(stmt, context, settings, transform_context).add_to(&mut extras)
                })
                .collect::<Vec<_>>()
                .join(";\n");
            let if_keyword = match case.tok {
                Keyword::Case => "if ",
                Keyword::Default => "",
                other => panic!("Found unexpected keyword used for switch statement: {other:?}",),
            };
            cases.push(format!("{if_keyword}{conditions} {{\n{block}\n}}"))
        }
        cases.join(" else ")
    } else {
        // Unwrap is safe here as we have already checked that tag exists when checking if we should convert to an if statement or not.
        let tag = switch.tag.as_ref().unwrap();
        let tag = convert_expr(tag, &GoType::Unknown, context, settings).add_to(&mut extras);
        let mut cases = vec![];
        for case in &switch.block.body {
            let context = &mut context.next_scope().unwrap();
            assert_eq!(context.scope.borrow().kind, ScopeKind::ExprSwitchBlock);
            let conditions = case
                .list
                .iter()
                .map(|cond| {
                    // only patterns are allowed in match statements here so we don't want to be doing any type casting or anything if we can avoid it so we pass `Unknown` here.
                    convert_expr(cond, &GoType::Unknown, context, settings).add_to(&mut extras)
                })
                .collect::<Vec<_>>()
                .join(" | ");
            let block = case
                .body
                .iter()
                .map(|stmt| {
                    convert_stmt(stmt, context, settings, transform_context).add_to(&mut extras)
                })
                .collect::<Vec<_>>()
                .join(";\n");
            // We don't know what statement finishes the block and some, like return statements require a trailing semicolon in match branches so we take the simple route and just wrap all branches in braces.
            let block = format!("{{\n{block}\n}}");
            let conditions = match case.tok {
                Keyword::Case => conditions,
                Keyword::Default => "_".to_string(),
                other => panic!("Found unexpected keyword used for switch statement: {other:?}",),
            };
            cases.push(format!("{conditions} => {block}"))
        }
        let cases = cases.join("\n");
        format!("match {tag} {{\n{cases}\n}}")
    };
    let switch = if let Some(init) = init {
        format!("{{\n{init};\n{switch}\n}}")
    } else {
        switch
    };
    WithExtraTypeDecls {
        extras,
        typ: switch,
    }
}

fn convert_type_switch_stmt(
    switch: &TypeSwitchStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::TypeSwitch);
    let init = switch
        .init
        .as_ref()
        .map(|init| convert_stmt(init, context, settings, transform_context).add_to(&mut extras));
    let tag = convert_expr(&switch.tag, &GoType::Unknown, context, settings).add_to(&mut extras);
    let mut cases = vec![];
    for case in &switch.block.body {
        let conditions = case
            .list
            .iter()
            .map(|cond| {
                let decl = switch
                    .decl
                    .as_ref()
                    .map(transform_ident)
                    .unwrap_or("_".to_string());
                match cond {
                    Type::Interface(interface) => {
                        // TODO both make this function return `WithExtraTypes` and also figure out how to implement go interfaces in rust correctly.
                        // Traits isn't going to do everything they do.
                        eprintln!(
                            "Cannot properly convert interfaces in type switch conditions yet"
                        );
                        // This is needed to make sure we traverse scopes correctly.
                        let _ = convert_unnamed_type(cond, context, settings, false, false).typ;
                        decl
                    }
                    cond => {
                        let typ = convert_unnamed_type(cond, context, settings, false, false).typ;
                        format!("{typ}({decl})")
                    }
                }
            })
            .collect::<Vec<String>>()
            .join(" | ");
        let context = &mut context.next_scope().unwrap();
        assert_eq!(context.scope.borrow().kind, ScopeKind::TypeSwitchBlock);
        let block = case
            .body
            .iter()
            .map(|stmt| {
                convert_stmt(stmt, context, settings, transform_context).add_to(&mut extras)
            })
            .collect::<Vec<_>>()
            .join(";\n");
        // We don't know what statement finishes the block and some, like return statements require a trailing semicolon in match branches so we take the simple route and just wrap all branches in braces.
        let block = format!("{{\n{block}\n}}");
        let conditions = match case.tok {
            Keyword::Case => conditions,
            Keyword::Default => "_".to_string(),
            other => panic!("Found unexpected keyword used for switch statement: {other:?}",),
        };
        cases.push(format!("{conditions} => {block}"))
    }
    let cases = cases.join("\n");
    let switch = format!("match {tag} {{\n{cases}\n}}");
    let switch = if let Some(init) = init {
        format!("{{\n{init};\n{switch}\n}}")
    } else {
        switch
    };
    WithExtraTypeDecls {
        extras,
        typ: switch,
    }
}

fn transform_select_statement(
    select: &crate::ast::SelectStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let body = select
        .body
        .body
        .iter()
        .map(|clause| {
            let context = &mut context.next_scope().unwrap();
            assert_eq!(context.scope.borrow().kind, ScopeKind::CommClause);
            let comm = if let Some(comm) = clause.comm.as_deref() {
                match comm {
                    // transform declarations to patterns
                    Statement::ShortVarDecl(decl) => {
                        convert_short_variable_decl_as_pattern(decl, context, settings)
                    }
                    _ => {
                        convert_stmt(comm, context, settings, transform_context).add_to(&mut extras)
                    }
                }
            } else {
                "else".to_string()
            };
            let handler = clause
                .body
                .iter()
                .map(|stmt| {
                    convert_stmt(stmt, context, settings, transform_context).add_to(&mut extras)
                })
                .collect::<Vec<_>>()
                .join(";\n");
            format!("{comm} => {{\n{handler}\n}}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let select = format!("select!{{\n{body}\n}}");
    WithExtraTypeDecls {
        extras,
        typ: select,
    }
}

/// Converts variable short form declarations to rust syntax.
/// This currently only outputs variables declared as let mut such as:
/// ```
/// let mut variable=value;
/// ```
/// This means that all variables are treated as mutable.
/// This function does not perform any type inference so will not output types on variables.
/// Multi variable declarations are split into multiple single variable declarations in rust.
///
fn convert_short_variable_decl(
    decl: &ShortVarDecl,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let (names, expected_types) = decl
        .name
        .iter()
        .map(|name| {
            let (expected_type, context) = context.get_variable_or_unknown(name.as_str());
            let expected_type = resolve_to_base_type(expected_type, context).0;
            let name = transform_ident(name);
            (format!("mut {name}"), expected_type)
        })
        .collect::<(Vec<_>, Vec<_>)>();
    let values = decl
        .values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            convert_expr(
                value,
                expected_types.get(i).unwrap_or(&GoType::Unknown),
                context,
                settings,
            )
            .add_to(&mut extras)
        })
        .collect::<Vec<_>>();

    let names = match names.as_slice() {
        [name] => name.clone(),
        names => {
            let names = names.join(", ");
            format!("({names})")
        }
    };

    let values = match values.as_slice() {
        [value] => value.to_string(),
        values => {
            let values = values.join(", ");
            format!("({values})")
        }
    };

    let decl = format!("let {names} = {values};");
    WithExtraTypeDecls { extras, typ: decl }
}

/// Converts variable short form declarations to rust patterns for the select statement.
/// This function does not perform any type inference so will not output types on variables.
// Outputted names do not have mut specifiers.
fn convert_short_variable_decl_as_pattern(
    decl: &ShortVarDecl,
    context: &mut Context,
    settings: &mut Settings,
) -> String {
    let mut extras = vec![];
    let names = decl.name.iter().map(transform_ident).collect::<Vec<_>>();
    let value =
        convert_expr(&decl.values[0], &GoType::Unknown, context, settings).add_to(&mut extras);
    let names = match names.as_slice() {
        [name] => name.clone(),
        names => {
            let names = names.join(", ");
            format!("({names})")
        }
    };

    let decl = format!("{names} = {value}");
    extras.push(decl);
    extras.join("\n")
}

fn convert_range_stmt(
    range_stmt: &RangeStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let key_and_val = range_stmt.key.is_some() && range_stmt.value.is_some();
    let expr =
        convert_expr(&range_stmt.expr, &GoType::Unknown, context, settings).add_to(&mut extras);
    let (expr_type, expr_context) = infer_type_for_expression(&range_stmt.expr, context);
    let expr_type = resolve_to_base_type(expr_type, expr_context).0;
    let expr = match expr_type {
        GoType::Basic(BasicType::Int) => {
            format!("0..{expr}")
        }
        GoType::Declared(Type::Slice(_) | Type::Array(_)) if key_and_val => {
            format!("({expr}).iter().enumerate()")
        }
        GoType::Basic(BasicType::String) => {
            if key_and_val {
                format!("{expr}.chars().enumerate()")
            } else {
                format!("{expr}.chars()")
            }
        }
        _ => expr,
    };
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::Range);

    let key = range_stmt
        .key
        .as_ref()
        .map(|key| convert_expr(key, &GoType::Unknown, context, settings).add_to(&mut extras));

    let val = range_stmt
        .value
        .as_ref()
        .map(|val| convert_expr(val, &GoType::Unknown, context, settings).add_to(&mut extras));
    let decl = match (key, val) {
        (Some(key), Some(val)) => format!("({key}, {val})"),
        (Some(var), None) | (None, Some(var)) => var,
        (None, None) => "_".to_string(),
    };

    let body = convert_block_stmt(&range_stmt.body, context, settings, transform_context)
        .add_to(&mut extras);

    // TODO We need to find a way to assign the variables outside of the loop scope if a simple "=" operator is used instead of ":=" for the range expression.
    let stmt = format!("for {decl} in {expr} {body}");
    WithExtraTypeDecls { typ: stmt, extras }
}

fn convert_for_stmt(
    for_stmt: &ForStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::For);
    let mut extras = vec![];
    let (loop_keyword, condition) = if let Some(cond) = &for_stmt.cond {
        (
            "while",
            convert_stmt(cond, context, settings, transform_context).add_to(&mut extras),
        )
    } else {
        ("loop", String::new())
    };

    let mut body = convert_block_stmt(&for_stmt.body, context, settings, transform_context)
        .add_to(&mut extras);
    if let Some(post) = &for_stmt.post {
        let post = convert_stmt(post, context, settings, transform_context).add_to(&mut extras);
        // We run the post condition at the end of the body, it's not as clean but it does the same job
        body = format!("{{\n{body};\n{post}\n}}");
    }

    let loop_stmt = format!("{loop_keyword} {condition}{body}");

    let stmt = if let Some(init) = &for_stmt.init {
        let init = convert_stmt(init, context, settings, transform_context).add_to(&mut extras);
        // We must put the init statement and following for block in it's own scope as variables declared in go init statements are local to the scope of the for statement they are declared for, hence the extra surrounding braces.
        format!("{{\n{init}\n{loop_stmt}\n}}")
    } else {
        loop_stmt
    };

    WithExtraTypeDecls { extras, typ: stmt }
}

fn convert_if_stmt(
    if_stmt: &IfStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    eprintln!("Scope kind entering if {:?}", context.scope.borrow().kind);
    let context = &mut context.next_scope().unwrap();
    assert_eq!(context.scope.borrow().kind, ScopeKind::If);
    // We must process this now even though we insert it in the output later as the init statement may include sub scopes such as function literals that we must traverse in order.
    let init = if let Some(init) = &if_stmt.init {
        let init = convert_stmt(init, context, settings, transform_context).add_to(&mut extras);
        // decl statements have semicolons inserted by default but others don't so we must insert one here.
        Some(format!("{init};"))
    } else {
        None
    };
    let cond = convert_expr(&if_stmt.cond, &GoType::bool(), context, settings).add_to(&mut extras);
    let body = convert_block_stmt(
        &if_stmt.body,
        &mut context.next_scope().unwrap(),
        settings,
        transform_context,
    )
    .add_to(&mut extras);
    let else_ = if let Some(else_) = &if_stmt.else_ {
        let else_ = convert_stmt(else_, context, settings, transform_context).add_to(&mut extras);
        // The else statement is either an if statement or a block statement so the formatting will work the same in rust as it will for go with braces and we don't need to do anything special.
        format!(" else {else_}")
    } else {
        String::new()
    };

    let stmt = if let Some(init) = init {
        // We must put the init statement and following if block in it's own scope as variables declared in go init statements are local to the scope of the if statement they are declared for, hence the extra surrounding braces.
        format!("{{\n{init}\nif {cond} {body}{else_}\n}}")
    } else {
        format!("if {cond} {body}{else_}")
    };

    WithExtraTypeDecls { extras, typ: stmt }
}

fn convert_branch_stmt(branch: &BranchStmt, _settings: &mut Settings) -> WithExtraTypeDecls {
    let label = branch.ident.as_ref().map(transform_ident);
    let control_flow = match &branch.key {
        Keyword::Continue => "continue",
        Keyword::Break => "break",
        Keyword::Goto => {
            eprint!("Warning: Cannot convert goto statements, inserting stub macro instead");
            // Return early here due to macro invocation instead of normal control flow construct.
            return WithExtraTypeDecls::single(format!("goto![{}]", label.unwrap()));
        }
        other => panic!("Unexpected keyword {other:?} found in branch statement"),
    };
    let label = label.map(|label| format!(" '{label}")).unwrap_or_default();
    WithExtraTypeDecls::single(format!("{control_flow}{label};"))
}

fn transform_return_statement(
    ret: &ReturnStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let ret = match ret.ret.as_slice() {
        [] => match &transform_context.default_function_return {
            None => "return;".to_string(),
            Some(variables) => match variables
                .iter()
                .map(transform_ident)
                .collect::<Vec<_>>()
                .as_slice()
            {
                [variable] => format!("return {variable}"),
                variables => format!("return ({})", variables.join(", ")),
            },
        },
        [expr] => {
            // TODO Infer type here
            let expr = convert_expr(expr, &GoType::Unknown, context, settings).add_to(&mut extras);
            format!("return {expr};")
        }
        exprs => {
            let exprs = exprs
                .iter()
                // TODO And here
                .map(|expr| {
                    convert_expr(expr, &GoType::Unknown, context, settings).add_to(&mut extras)
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("return ({exprs});")
        }
    };
    WithExtraTypeDecls { extras, typ: ret }
}

fn convert_label_stmt(
    labeled_stmt: &LabeledStmt,
    context: &mut Context,
    settings: &mut Settings,
    transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let stmt =
        convert_stmt(&labeled_stmt.stmt, context, settings, transform_context).add_to(&mut extras);
    let name = transform_ident(&labeled_stmt.name);
    let stmt = match *labeled_stmt.stmt {
        Statement::Range(_) | Statement::For(_) => format!("'{name}: {stmt}"),
        _ => format!("label![{name}];\n{stmt}"),
    };
    WithExtraTypeDecls { extras, typ: stmt }
}

fn convert_inc_dec_stmt(
    inc_dec_stmt: &crate::ast::IncDecStmt,
    context: &mut Context,
    settings: &mut Settings,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let exp =
        convert_expr(&inc_dec_stmt.expr, &GoType::int(), context, settings).add_to(&mut extras);
    let stmt = match inc_dec_stmt.op {
        Operator::Inc => format!("{exp} += 1"),
        Operator::Dec => format!("{exp} -= 1"),
        other => panic!("Can only have -- or ++ in IncDec statement, got: {other:?}"),
    };
    WithExtraTypeDecls { typ: stmt, extras }
}

fn convert_go_stmt(
    go_stmt: &crate::ast::GoStmt,
    context: &mut Context,
    settings: &mut Settings,
    _transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let call = convert_call(&go_stmt.call, context, settings).add_to(&mut extras);
    let stmt = format!("std::thread::spawn(|| {call})");

    WithExtraTypeDecls { extras, typ: stmt }
}

fn convert_defer_stmt(
    defer_stmt: &crate::ast::DeferStmt,
    context: &mut Context,
    settings: &mut Settings,
    _transform_context: &TransformContext,
) -> WithExtraTypeDecls {
    let mut extras = vec![];
    let call = convert_call(&defer_stmt.call, context, settings).add_to(&mut extras);
    let stmt = format!("let _defer = core::mem::DropGuard::new((), || {call});");
    WithExtraTypeDecls { extras, typ: stmt }
}
