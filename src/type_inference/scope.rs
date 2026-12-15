use std::{
    cell::{RefCell, RefMut},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

use super::{BasicType, GoType};

/// Contains lists of variables declared and used in a given program scope such as the entire program or a function.
#[derive(Debug)]
pub struct Scope {
    //Named generics, or declared types in this scope
    pub types: HashMap<String, GoType>,
    /// function arguments or variables declared in this scope
    pub variables: HashMap<String, Variable>,
    /// Functions declared in this scope with their own arguments and local variables
    // TODO Try remove this
    // We had it as just a normal field but eventually this didn't work with the Context struct.
    pub sub_scopes: Vec<Rc<RefCell<Scope>>>,
    // This is mainly for debugging and catching program errors.
    pub kind: ScopeKind,
    // We don't need to modify this string but will need access to it in many places so this lets us clone the string without allocating and copying each time.
    // See discussion and linked video at `https://users.rust-lang.org/t/arc-str-is-better-than-string-was-i-using-the-wrong-string-type/99789`
    pub package: Arc<str>,
}

impl Scope {
    pub fn new_universe() -> Self {
        Self {
            types: [
                "any",
                "byte",
                "comparable",
                "complex64",
                "complex128",
                "error",
                "float32",
                "float64",
                "int8",
                "int16",
                "int32",
                "int64",
                "rune",
                "uint",
                "uint8",
                "uint16",
                "uint32",
                "uint64",
                "uintptr",
            ]
            .into_iter()
            .map(|name| (name, GoType::Unknown))
            .chain([
                ("bool", GoType::Basic(BasicType::Bool)),
                ("int", GoType::Basic(BasicType::Int)),
                ("string", GoType::Basic(BasicType::String)),
            ])
            .map(|(name, typ)| (name.to_string(), typ))
            .collect(),
            variables: [
                "Append", "Copy", "Clear", "Close", "complex", "real", "imag", "delete", "len",
                "cap", "make", "min", "max", "new", "panic", "recover", "print",
                "println", //functions
                "nil",     // Zero value:
            ]
            .into_iter()
            .map(|s| (s, GoType::Unknown))
            .chain([
                // Constants:
                ("true", GoType::Basic(BasicType::Bool)),
                ("false", GoType::Basic(BasicType::Bool)),
                ("iota", GoType::Basic(BasicType::Int)),
            ])
            .map(|(name, typ)| {
                (
                    name.to_string(),
                    Variable {
                        name: name.to_string(),
                        typ,
                        constant: false,
                    },
                )
            })
            .collect(),
            sub_scopes: vec![],
            kind: ScopeKind::Universe,
            package: Arc::from(""),
        }
    }

    pub fn add_variable(&mut self, name: String, typ: GoType, constant: bool) {
        self.variables.insert(
            name.clone(),
            Variable {
                name,
                typ,
                constant,
            },
        );
    }

    pub fn set_variable_type(&mut self, name: &str, typ: GoType) {
        self.variables.get_mut(name).unwrap().typ = typ;
    }

    pub fn add_type(&mut self, name: String, typ: impl Into<GoType>) {
        self.types.insert(name, typ.into());
    }

    pub fn add_types<I: IntoIterator<Item = (String, GoType)>>(&mut self, types: I) {
        self.types.extend(types);
    }

    pub fn new_sub_scope(&mut self, kind: ScopeKind) -> RefMut<'_, Self> {
        let scope = Self {
            types: HashMap::new(),
            variables: HashMap::new(),
            sub_scopes: vec![],
            kind,
            package: self.package.clone(),
        };
        let sub_scope = Rc::new(RefCell::new(scope));
        self.sub_scopes.push_mut(sub_scope.clone()).borrow_mut()
    }

    pub fn new_package_scope(&mut self, name: &str) -> RefMut<'_, Self> {
        let scope = Self {
            types: HashMap::new(),
            variables: HashMap::new(),
            sub_scopes: vec![],
            // We just do file here because we only process single files currently.
            // TODO Fix this.
            kind: ScopeKind::File,
            package: Arc::from(name),
        };
        let sub_scope = Rc::new(RefCell::new(scope));
        self.sub_scopes.push_mut(sub_scope.clone()).borrow_mut()
    }

    // Clones the variable out rather then returning a reference
    // Probably more efficient then doing any mapping with closures.
    pub fn get_variable(&self, name: &str) -> Option<GoType> {
        self.variables.get(name).map(|v| &v.typ).cloned()
    }

    // Clones the variable out rather then returning a reference
    // Probably more efficient then doing any mapping with closures.
    pub fn get_type(&self, name: &str) -> Option<GoType> {
        self.types.get(name).cloned()
    }
}

#[derive(Clone, Debug)]
pub struct Variable {
    pub name: String,
    pub typ: GoType,
    pub constant: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScopeKind {
    FunctionDecl,
    FunctionLit,
    Type,
    If,
    For,
    Range,
    ExprSwitch,
    TypeSwitch,
    Block,
    File,
    Package,
    Universe,
    InterfaceMethod,
    CommClause,
    IfBlock,
    ExprSwitchBlock,
    TypeSwitchBlock,
}
