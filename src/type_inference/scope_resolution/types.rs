use std::cell::RefMut;

use crate::ast::{Field, FuncType, InterfaceElem, Type, TypeElem, TypeTerm, UnderLyingType};

use super::{GoType, Scope, ScopeKind};

pub fn find_scopes_in_type(typ: &Type, scope: &mut Scope) {
    match typ {
        Type::Map(map_type) => {
            find_scopes_in_type(&map_type.key, scope);
            find_scopes_in_type(&map_type.val, scope)
        }
        Type::Array(array_type) => find_scopes_in_type(&array_type.typ, scope),
        Type::Slice(slice_type) => find_scopes_in_type(&slice_type.typ, scope),
        Type::Channel(channel_type) => find_scopes_in_type(&channel_type.typ, scope),
        Type::Pointer(pointer_type) => find_scopes_in_type(&pointer_type.typ, scope),
        Type::Paren(typ) => find_scopes_in_type(&typ.typ, scope),
        Type::Name(_name_type) => {}
        Type::Instantiated(instantiated_type) => {
            for typ in &instantiated_type.arguments {
                find_scopes_in_type(typ, scope)
            }
        }
        Type::Struct(struct_type) => {
            for field in &struct_type.fields {
                if let Field::Named(named_field) = &field.field {
                    find_scopes_in_type(&named_field.typ, scope)
                }
            }
        }
        Type::Interface(interface_type) => {
            for element in &interface_type.elements {
                match element {
                    InterfaceElem::Method(method_elem) => {
                        let _ = get_scope_for_function_type(
                            &method_elem.typ,
                            ScopeKind::InterfaceMethod,
                            scope,
                        );
                    }
                    InterfaceElem::Type(type_elem) => find_scopes_in_type_elem(type_elem, scope),
                }
            }
        }
        Type::Function(func_type) => {
            let _ = get_scope_for_function_type(func_type, ScopeKind::Type, scope);
        }
    }
}

pub fn get_scope_for_function_type<'a>(
    func_type: &FuncType,
    scope_kind: ScopeKind,
    scope: &'a mut Scope,
) -> RefMut<'a, Scope> {
    let mut scope = scope.new_sub_scope(scope_kind);
    for type_param in &func_type.typ_params {
        let typ = GoType::TypeParam(type_param.constraint.clone());
        find_scopes_in_type_elem(&type_param.constraint, &mut scope);
        for name in &type_param.name {
            scope.add_type(name.name.clone(), typ.clone());
        }
    }

    for param in &func_type.params {
        find_scopes_in_type(&param.typ, &mut scope);
        let typ = GoType::Declared(param.typ.clone());
        for name in &param.identifiers {
            scope.add_variable(name.name.clone(), typ.clone(), false);
        }
    }

    for param in &func_type.result {
        find_scopes_in_type(&param.typ, &mut scope);
        let typ = GoType::Declared(param.typ.clone());
        for name in &param.identifiers {
            scope.add_variable(name.name.clone(), typ.clone(), false);
        }
    }

    scope
}

fn find_scopes_in_type_elem(type_elem: &TypeElem, scope: &mut Scope) {
    type_elem.types.iter().for_each(|term| match term {
        TypeTerm::Type(typ) | TypeTerm::UnderLyingType(UnderLyingType { typ }) => {
            find_scopes_in_type(typ, scope)
        }
    })
}
