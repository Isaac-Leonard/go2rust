use std::path::PathBuf;

pub struct Settings {
    pub anonymous_name_counter: usize,
    pub exclude_files: Vec<PathBuf>,
    pub go_stdlib: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            anonymous_name_counter: 0,
            exclude_files: vec![],
            go_stdlib: None,
        }
    }
}

impl Settings {
    pub fn new(exclude_files: Vec<PathBuf>, go_stdlib: Option<PathBuf>) -> Self {
        Self {
            anonymous_name_counter: 0,
            exclude_files,
            go_stdlib,
        }
    }
}
