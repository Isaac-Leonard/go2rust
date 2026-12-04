pub mod ast;
pub mod cli;
pub mod hooks;
pub mod transform;
pub mod type_inference;
pub mod utils;

use std::{cell::RefCell, rc::Rc};

use clap::Parser;
use cli::Cli;
use hooks::{
    apply::pre,
    pre::{
        replace_make_with_default, return_slice_to_vec, transform_switches_with_fallthrough_to_if,
        upper_case_string_types,
    },
};
use type_inference::{Context, find_use_idents, infer_types_for_file};

fn main() {
    let cli = Cli::parse();
    let ast = match gosyn::parse_file(cli.input) {
        Ok(ast) => ast,
        Err(err) => {
            eprintln!("Failed to parse file, got error: {err}");
            return;
        }
    };

    let mut ast = ast.into();
    let scope = Rc::new(RefCell::new(find_use_idents(&ast)));
    let mut context = Context::new(scope.clone());
    let hooks = pre::Hooks {
        types: vec![&upper_case_string_types],
        func_types: vec![&return_slice_to_vec],
        statements: vec![&transform_switches_with_fallthrough_to_if],
        expressions: vec![&replace_make_with_default],
    };

    pre::apply(&mut ast, &mut context, &hooks);
    let scope = Rc::new(RefCell::new(find_use_idents(&ast)));

    infer_types_for_file(&ast, scope.clone());
    let mut context = Context::new(scope).next_scope().unwrap();

    match transform::convert_ast(ast, &mut context) {
        Ok(mut converted) => {
            if cli.go_stdlib {
                converted = include_str!("../go-stdlib/lib.rs").to_string() + converted.as_str();
            }
            if let Some(output) = cli.output {
                if let Err(err) = std::fs::write(output, converted) {
                    eprintln!("Failed to write file: got err {err}");
                }
            } else {
                println!("{converted}");
            }
        }
        Err(err) => {
            eprintln!("Could not convert file, got error: {err}");
        }
    }
}
