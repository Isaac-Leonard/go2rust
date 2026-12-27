use std::{
    cell::{Ref, RefCell, RefMut},
    rc::Rc,
};

use super::{GoType, Scope, ScopeKind};

// TODO This needs to be fully refactored.
// There should be a way to make this work purely with references and not need to rely on interior mutability but I so far haven't figured it out after much trying.
// We derive clone here so we can pass a copy of this context to type resolution functions.
#[derive(Clone, Debug)]
pub struct Context {
    pub scope: Rc<RefCell<Scope>>,
    // This is kinda silly but because we're cloning this struct everywhere this is needed for now
    pos: Rc<RefCell<usize>>,
    parents: Vec<Rc<RefCell<Scope>>>,
}

impl Context {
    pub fn new(scope: Rc<RefCell<Scope>>) -> Self {
        Self {
            scope,
            pos: Rc::new(RefCell::new(0)),
            parents: vec![],
        }
    }

    fn get_current_scope_mut(&mut self) -> RefMut<'_, Scope> {
        self.scope.borrow_mut()
    }

    fn get_current_scope(&self) -> Ref<'_, Scope> {
        self.scope.borrow()
    }

    /// Traverses scopes until it finds the given variable and returns it's type, cloning it to not deal with any references.
    // Looks at all scopes above this one and in the file scopes of the package this scope is in.
    /// Returns `None` if the variable cannot be found.
    pub fn get_variable_or(&self, name: &str) -> Option<(GoType, Self)> {
        if let Some(var) = self.get_local_variable(name) {
            return Some((var, self.clone()));
        }
        for (i, scope) in self.parents.iter().enumerate() {
            if let Some(var) = scope.borrow().get_variable(name) {
                return Some((
                    var,
                    Self {
                        scope: scope.clone(),
                        parents: self.parents[i + 1..].to_vec(),
                        pos: Rc::new(RefCell::new(0)),
                    },
                ));
            }
            if scope.borrow().kind == ScopeKind::Package {
                for scope in &scope.borrow().sub_scopes {
                    if let Some(var) = scope.borrow().get_variable(name) {
                        return Some((
                            var,
                            Self {
                                scope: scope.clone(),
                                parents: self.parents[i..].to_vec(),
                                pos: Rc::new(RefCell::new(0)),
                            },
                        ));
                    }
                }
            }
        }
        None
    }

    /// Traverses scopes until it finds the given variable and returns it's type, cloning it to not deal with any references.
    /// Returns `None` if the variable cannot be found.
    pub fn get_variable_or_unknown(&self, name: &str) -> (GoType, Self) {
        if let Some(var) = self.get_local_variable(name) {
            return (var, self.clone());
        }
        for (i, scope) in self.parents.iter().enumerate() {
            if let Some(var) = scope.borrow().get_variable(name) {
                return (
                    var,
                    Self {
                        scope: scope.clone(),
                        parents: self.parents[i + 1..].to_vec(),
                        pos: Rc::new(RefCell::new(0)),
                    },
                );
            }
            if scope.borrow().kind == ScopeKind::Package {
                for scope in &scope.borrow().sub_scopes {
                    if let Some(var) = scope.borrow().get_variable(name) {
                        return (
                            var,
                            Self {
                                scope: scope.clone(),
                                parents: self.parents[i..].to_vec(),
                                pos: Rc::new(RefCell::new(0)),
                            },
                        );
                    }
                }
            }
        }
        (GoType::Unknown, self.clone())
    }

    /// Returns the next subscope expected by the program.
    pub fn next_scope(&mut self) -> Option<Self> {
        let mut parents = self.parents.clone();
        parents.insert(0, self.scope.clone());
        let new_context = Self {
            scope: self
                .scope
                .borrow_mut()
                .sub_scopes
                .get(*self.pos.borrow())?
                .clone(),
            pos: Rc::new(RefCell::new(0)),
            parents,
        };
        *self.pos.borrow_mut() += 1;

        Some(new_context)
    }

    pub fn set_variable_type(&mut self, name: &str, typ: GoType) {
        self.get_current_scope_mut().set_variable_type(name, typ);
    }

    /// Returns the type for the given variable if it is found in the current scope otherwise returns `None`.
    pub fn get_local_variable(&self, name: &str) -> Option<GoType> {
        self.get_current_scope().get_variable(name)
    }

    /// Sets the type for the given variable in the current scope.
    pub fn set_local_variable(&mut self, name: &str, typ: GoType) {
        self.get_current_scope_mut().set_variable_type(name, typ)
    }

    /// Returns the type for the given variable if it is found in the current scope otherwise returns `None`.
    pub fn get_local_type(&self, name: &str) -> Option<GoType> {
        self.get_current_scope().get_type(name)
    }

    /// Sets the type for the given variable in the current scope.
    pub fn set_local_type(&mut self, name: &str, typ: GoType) {
        self.get_current_scope_mut().add_type(name.to_string(), typ)
    }

    pub fn get_type(&self, name: &str) -> Option<(GoType, Self)> {
        if let Some(var) = self.get_local_type(name) {
            return Some((var, self.clone()));
        }
        for (i, scope) in self.parents.iter().enumerate() {
            if let Some(var) = scope.borrow().get_type(name) {
                return Some((
                    var,
                    Self {
                        scope: scope.clone(),
                        parents: self.parents[i + 1..].to_vec(),
                        pos: Rc::new(RefCell::new(0)),
                    },
                ));
            }
            if scope.borrow().kind == ScopeKind::Package {
                for scope in &scope.borrow().sub_scopes {
                    if let Some(var) = scope.borrow().get_type(name) {
                        return Some((
                            var,
                            Self {
                                scope: scope.clone(),
                                parents: self.parents[i..].to_vec(),
                                pos: Rc::new(RefCell::new(0)),
                            },
                        ));
                    }
                }
            }
        }
        None
    }

    pub fn get_type_or_unknown(&self, name: &str) -> (GoType, Self) {
        if let Some(var) = self.get_local_type(name) {
            return (var, self.clone());
        }
        for (i, scope) in self.parents.iter().enumerate() {
            if let Some(var) = scope.borrow().get_type(name) {
                return (
                    var,
                    Self {
                        scope: scope.clone(),
                        parents: self.parents[i + 1..].to_vec(),
                        pos: Rc::new(RefCell::new(0)),
                    },
                );
            }
            if scope.borrow().kind == ScopeKind::Package {
                for scope in &scope.borrow().sub_scopes {
                    if let Some(var) = scope.borrow().get_type(name) {
                        return (
                            var,
                            Self {
                                scope: scope.clone(),
                                parents: self.parents[i..].to_vec(),
                                pos: Rc::new(RefCell::new(0)),
                            },
                        );
                    }
                }
            }
        }
        (GoType::Unknown, self.clone())
    }
}
