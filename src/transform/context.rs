use std::collections::HashMap;

use crate::ast::{Ident, StructType};

pub struct TransformContext {
    pub default_function_return: Option<Vec<Ident>>,
}

pub struct ExtraDecls {
    pub decls: HashMap<AnonymusType, Ident>,
}

pub enum AnonymusType {
    Struct(StructType),
}
