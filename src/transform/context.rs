use crate::ast::Ident;

pub struct TransformContext {
    pub default_function_return: Option<Vec<Ident>>,
}
