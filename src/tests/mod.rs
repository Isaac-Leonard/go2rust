use std::path::Path;
use std::{cell::RefCell, rc::Rc};

use gosyn::Parser;

use crate::hooks::apply::pre;
use crate::hooks::pre::{
    replace_make_with_default, return_slice_to_vec, transform_switches_with_fallthrough_to_if,
};
use crate::type_inference::scope_resolution::find_idents_in_file;
use crate::type_inference::type_assignment::infer_types_for_file;
use crate::{Context, global_data::Settings, transform::convert_source, type_inference::Scope};

#[test_each::path(glob = "src/tests/test-data/*")]
fn test(dir: &Path) {
    let mut parser = Parser::from_file(dir.join("input.go")).unwrap();
    let mut file = parser
        .parse_file()
        .inspect_err(|e| eprintln!("{e:?}"))
        .unwrap()
        .into();
    let scope = Rc::new(RefCell::new(Scope::new_universe()));
    find_idents_in_file(&file, &mut scope.borrow_mut());
    let hooks = pre::Hooks {
        types: vec![],
        func_types: vec![&return_slice_to_vec],
        statements: vec![&transform_switches_with_fallthrough_to_if],
        expressions: vec![&replace_make_with_default],
    };

    pre::apply_to_file(&mut file, &mut Context::new(scope.clone()), &hooks);
    let scope = Rc::new(RefCell::new(Scope::new_universe()));
    find_idents_in_file(&file, &mut scope.borrow_mut());
    infer_types_for_file(
        &file,
        &mut Context::new(scope.clone()).next_scope().unwrap(),
    );
    let got = convert_source(
        file,
        &mut Context::new(scope).next_scope().unwrap(),
        &mut Settings::default(),
    )
    .unwrap();
    let output_path = dir.join("output.rs");
    if let Ok(expected) = std::fs::read_to_string(&output_path) {
        let mut settings = insta::Settings::clone_current();
        settings.set_snapshot_path(dir);
        settings.set_omit_expression(true);
        settings.set_prepend_module_to_snapshot(false);
        settings.set_snapshot_suffix("");
        settings._private_inner_mut();

        settings.bind(|| {
            insta::assert_binary_snapshot!("output.rs", got.into());
        });
    } else {
        std::fs::write(output_path, got).unwrap();
    }
}
