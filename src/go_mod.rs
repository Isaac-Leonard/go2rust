use std::collections::HashMap;

pub struct GoMod {
    module: String,
    go_tools_version: Option<String>,
    go_minimum_version: Option<String>,
    toolchain: Option<String>,
    go_debug: Option<HashMap<String, String>>,
    require: Option<HashMap<String, String>>,
    tool: Vec<String>,
    replacements: Option<Vec<Replace>>,

    exclude: Option<HashMap<String, String>>,
    ignore: Option<Vec<String>>,
}

pub struct Replace {
    module_path: String,
    module_version: Option<String>,
    replacement_path: String,
    Replacement_version: Option<String>,
}

pub struct Retract {
    version: RetractVersion,
    rationale: Option<String>,
}

pub enum RetractVersion {
    Single(String),
    Range(String, String),
}

fn read_to_go_mod(content: &str) -> Result<GoMod, String> {
    todo![]
}

pub enum Token<'a> {
    String(&'a str),
    Module,
    Go,
    Rationale,
    Replace,
    OpenBracket,
    CloseBracket,
}

fn tokenise<'a>(content: &str, buffer: &mut Vec<Token>) -> Vec<Token<'a>> {
    todo![]
}
