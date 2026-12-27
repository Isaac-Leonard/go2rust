use crate::ast::{FuncType, Type, TypeElem};

// TODO Figure out what we want this to actually represent
// And furthermore how we want to represent types that are declared and infered.
#[derive(Clone, Debug, PartialEq)]
pub enum GoType {
    Basic(BasicType),
    Function(FuncType),
    Declared(Type),
    Unknown,
    TypeParam(TypeElem),
    Type(Type),
    Pointer(Box<GoType>),
    /// For function returns
    List(Vec<Type>),
}

impl GoType {
    /// Returns `true` if the go type is [`Unknown`].
    ///
    /// [`Unknown`]: GoType::Unknown
    #[must_use]
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown)
    }

    /// Returns `true` if the go type is [`Basic(Int)`].
    ///
    /// [`Basic`]: GoType::Basic
    /// [`Int`]: BasicType::Int
    #[must_use]
    pub fn is_int(&self) -> bool {
        matches!(self, Self::Basic(BasicType::Int))
    }

    pub fn int() -> Self {
        Self::Basic(BasicType::Int)
    }

    /// Returns `true` if the go type is [`Basic(Bool)`].
    ///
    /// [`Basic`]: GoType::Basic
    /// [`Bool`]: BasicType::Bool
    #[must_use]
    pub fn is_bool(&self) -> bool {
        matches!(self, Self::Basic(BasicType::Bool))
    }

    pub fn bool() -> Self {
        Self::Basic(BasicType::Bool)
    }

    /// Returns `true` if the go type is [`Basic(String)`].
    ///
    /// [`Basic`]: GoType::Basic
    /// [`Bool`]: BasicType::Bool
    #[must_use]
    pub fn is_string(&self) -> bool {
        matches!(self, Self::Basic(BasicType::String))
    }

    pub fn string() -> Self {
        Self::Basic(BasicType::String)
    }

    /// Returns `true` if the go type is [`Basic(Char)`].
    ///
    /// [`Basic`]: GoType::Basic
    /// [`Char`]: BasicType::Char
    #[must_use]
    pub fn is_char(&self) -> bool {
        matches!(self, Self::Basic(BasicType::Char))
    }

    pub fn char() -> Self {
        Self::Basic(BasicType::Char)
    }
}

impl Default for GoType {
    fn default() -> Self {
        Self::Unknown
    }
}

impl From<Type> for GoType {
    fn from(value: Type) -> Self {
        Self::Declared(value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BasicType {
    Bool,
    String,
    Int,
    Float,
    Imag,
    Char,
}
