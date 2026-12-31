use std::collections::HashMap;

use crate::{
    ast::{Ident, InterfaceType, StructType, Type},
    global_data::Settings,
    type_inference::{Context, GoType},
};

use super::types::convert_named_type;

pub struct TransformContext {
    pub default_function_return: Option<Vec<Ident>>,
}

/// This is used to hold type declarations that cannot be inserted in place but that need to be inserted somewhere.
/// This is needed because Go allows for nameless structs and interfaces but rust does not so we must give them names and declare them separately then reference their names in place.
/// Anonymous types are added to this type during transformation and are outputted at the end, either at the top of the transformed file or in a separate file imported by the transformed code.
/// This uses a `HashMap` internally to ensure we only generate types once when the same anonymous type is used in multiple places in the code as in go, anonymous types are identical if they have the same underlying structture so the transformed code will refer to the same struct in rust from multiple places.
/// The `HashMap` associates anonymous types with an `Ident` that can be used to refer to them in place.
#[derive(Default)]
pub struct ExtraDecls {
    pub decls: HashMap<AnonymousType, AnonymousData>,
}

impl ExtraDecls {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<'a>(
        &'a mut self,
        decl: AnonymousType,
        settings: &mut Settings,
        context: &mut Context,
    ) -> &'a Ident {
        let data = match self.decls.get(&decl) {
            None => {
                let name = generate_type_name(&decl, settings);
                // TODO Check this can't loop infinitely
                let source =
                    convert_named_type(&name, &decl.clone().into(), false, context, settings, self);
                self.decls
                    .insert(decl.clone(), AnonymousData { name, source });
                self.decls.get(&decl).unwrap()
            }
            Some(data) => data,
        };
        context.set_local_type(data.name.as_str(), decl.into());
        &data.name
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AnonymousType {
    Struct(StructType),
    Interface(InterfaceType),
}

impl From<AnonymousType> for GoType {
    fn from(value: AnonymousType) -> Self {
        GoType::Declared(value.into())
    }
}

impl From<AnonymousType> for Type {
    fn from(value: AnonymousType) -> Self {
        match value {
            AnonymousType::Struct(struct_type) => Type::Struct(struct_type),
            AnonymousType::Interface(interface_type) => Type::Interface(interface_type),
        }
    }
}

// TODO make this return an `Ident`
fn generate_type_name(typ: &AnonymousType, settings: &mut Settings) -> Ident {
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

pub struct AnonymousData {
    name: Ident,
    // TODO this is the source at the point of the program where this was first encounted so may have references to Declared types that will not resolve.
    pub source: String,
}
