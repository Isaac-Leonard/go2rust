use std::{collections::HashMap, ffi::OsStr};

use gosyn::parse_file;

use crate::ast::Package;

/// parse a directory recursively to packages
pub fn parse_project<P: AsRef<std::path::Path>>(
    dir_path: P,
) -> Result<HashMap<String, Package>, std::io::Error> {
    let go = &OsStr::new("go");
    let mut result = HashMap::new();
    for file in std::fs::read_dir(&dir_path)? {
        let file = file?;
        let path = file.path();
        if file.file_type()?.is_dir() {
            let dir = parse_project(path)?;
            result.extend(dir);
        } else if file.file_type()?.is_file() && path.extension() == Some(go) {
            let file = parse_file(&path).unwrap();
            result
                .entry(dir_path.as_ref().to_str().unwrap().to_string())
                .or_insert(Package {
                    name: file.pkg_name.clone().into(),
                    // FIXME: here will be executed in every loop
                    path: dir_path.as_ref().into(),
                    files: vec![],
                })
                .files
                .push(file.into());
        }
    }

    Ok(result)
}
