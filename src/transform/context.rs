use std::collections::HashMap;

use crate::{
    ast::{Ident, InterfaceType, StructType},
    global_data::Settings,
};

pub struct TransformContext {
    pub default_function_return: Option<Vec<Ident>>,
}

pub struct ExtraDecls {
    pub decls: HashMap<AnonymousType, Ident>,
}

impl ExtraDecls {
    pub fn add(&mut self, decl: AnonymousType, settings: &mut Settings) -> &Ident {
        self.decls
            .entry(decl.clone())
            .or_insert_with(|| generate_type_name(decl, settings))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AnonymousType {
    Struct(StructType),
    Interface(InterfaceType),
}

// TODO make this return an `Ident`
fn generate_type_name(typ: AnonymousType, settings: &mut Settings) -> Ident {
    let count = next_anon_count(settings);
    let name = match typ {
        AnonymousType::Struct(_) => format!("AnonymousStruct{count}"),
        AnonymousType::Interface(_) => format!("AnonymousInterface{count}"),
    };
    Ident { name }
}

fn next_anon_count(settings: &mut Settings) -> usize {
    settings.anonymous_name_counter += 1;
    settings.anonymous_name_counter
}
