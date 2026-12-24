pub mod ast;
pub mod cli;
pub mod global_data;
pub mod go_mod;
pub mod hooks;
pub mod package;
pub mod thread_pool;
pub mod transform;
pub mod type_inference;
pub mod utils;

use std::{cell::RefCell, rc::Rc};

use clap::Parser;
use cli::Cli;
use global_data::Settings;
use hooks::{
    apply::pre,
    pre::{
        replace_make_with_default, return_slice_to_vec, transform_switches_with_fallthrough_to_if,
        upper_case_string_types,
    },
};
use package::parse_project;
use type_inference::{
    Context, Scope, scope_resolution::find_scopes_in_program, type_assignment::infer_types,
};

fn main() {
    let cli = Cli::parse();
    let mut settings = Settings::new(
        cli.exclude
            .iter()
            .filter_map(|p| p.canonicalize().ok())
            .collect(),
    );
    let mut ast = match parse_project(cli.input.clone(), &mut settings) {
        Ok(ast) => ast,
        Err(err) => {
            eprintln!("Failed to parse file, got error: {err}");
            return;
        }
    };

    let scope = Rc::new(RefCell::new(Scope::new_universe()));
    find_scopes_in_program(&ast, &mut scope.borrow_mut());
    let hooks = pre::Hooks {
        types: vec![&upper_case_string_types],
        func_types: vec![&return_slice_to_vec],
        statements: vec![&transform_switches_with_fallthrough_to_if],
        expressions: vec![&replace_make_with_default],
    };

    pre::apply(&mut ast, &mut Context::new(scope.clone()), &hooks);
    let scope = Rc::new(RefCell::new(Scope::new_universe()));
    find_scopes_in_program(&ast, &mut scope.borrow_mut());

    infer_types(&ast, &mut Context::new(scope.clone()));
    let mut context = Context::new(scope);

    if let Err(err) = transform::convert_project(
        ast,
        &mut context,
        cli.input.clone(),
        cli.output.clone().unwrap(),
        &mut settings,
    ) {
        eprintln!("Could not convert file, got error: {err}");
    }
}
