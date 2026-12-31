use gosyn::token as gosyn;

use strum::{EnumString, IntoStaticStr};

#[derive(Copy, Clone, Eq, PartialEq, Debug, Hash, EnumString, IntoStaticStr)]
pub enum Operator {
    #[strum(serialize = "+")]
    Add,
    #[strum(serialize = "-")]
    Sub,
    #[strum(serialize = "*")]
    Star,
    #[strum(serialize = "/")]
    Quo,
    #[strum(serialize = "%")]
    Rem,

    #[strum(serialize = "&")]
    And,
    #[strum(serialize = "|")]
    Or,
    #[strum(serialize = "^")]
    Xor,
    #[strum(serialize = "<<")]
    Shl,
    #[strum(serialize = ">>")]
    Shr,
    #[strum(serialize = "&^")]
    AndNot,

    #[strum(serialize = "+=")]
    AddAssign,
    #[strum(serialize = "-=")]
    SubAssign,
    #[strum(serialize = "*=")]
    MulAssign,
    #[strum(serialize = "/=")]
    QuoAssign,
    #[strum(serialize = "%=")]
    RemAssign,

    #[strum(serialize = "&=")]
    AndAssign,
    #[strum(serialize = "|=")]
    OrAssign,
    #[strum(serialize = "^=")]
    XorAssign,
    #[strum(serialize = "<<=")]
    ShlAssign,
    #[strum(serialize = ">>=")]
    ShrAssign,
    #[strum(serialize = "&^=")]
    AndNotAssign,

    #[strum(serialize = "&&")]
    AndAnd,
    #[strum(serialize = "||")]
    OrOr,
    #[strum(serialize = "<-")]
    Arrow,
    #[strum(serialize = "++")]
    Inc,
    #[strum(serialize = "--")]
    Dec,

    #[strum(serialize = "==")]
    Equal,
    #[strum(serialize = "<")]
    Less,
    #[strum(serialize = ">")]
    Greater,
    #[strum(serialize = "=")]
    Assign,
    #[strum(serialize = "!")]
    Not,
    #[strum(serialize = "~")]
    Tiled,

    #[strum(serialize = "!=")]
    NotEqual,
    #[strum(serialize = "<=")]
    LessEqual,
    #[strum(serialize = ">=")]
    GreaterEqual,
    #[strum(serialize = ":=")]
    Define,
    #[strum(serialize = "...")]
    DotDotDot,

    #[strum(serialize = "(")]
    ParenLeft,
    #[strum(serialize = ")")]
    ParenRight,
    #[strum(serialize = "[")]
    BarackLeft,
    #[strum(serialize = "]")]
    BarackRight,
    #[strum(serialize = "{")]
    BraceLeft,
    #[strum(serialize = "}")]
    BraceRight,

    #[strum(serialize = ",")]
    Comma,
    #[strum(serialize = ":")]
    Colon,
    #[strum(serialize = ".")]
    Dot,
    #[strum(serialize = ";")]
    SemiColon,
    #[strum(serialize = ".(")]
    TypeAssert,
}

impl From<gosyn::Operator> for Operator {
    fn from(value: gosyn::Operator) -> Self {
        match value {
            gosyn::Operator::Add => Self::Add,
            gosyn::Operator::Sub => Self::Sub,
            gosyn::Operator::Star => Self::Star,
            gosyn::Operator::Quo => Self::Quo,
            gosyn::Operator::Rem => Self::Rem,
            gosyn::Operator::And => Self::And,
            gosyn::Operator::Or => Self::Or,
            gosyn::Operator::Xor => Self::Xor,
            gosyn::Operator::Shl => Self::Shl,
            gosyn::Operator::Shr => Self::Shr,
            gosyn::Operator::AndNot => Self::AndNot,
            gosyn::Operator::AddAssign => Self::AddAssign,
            gosyn::Operator::SubAssign => Self::SubAssign,
            gosyn::Operator::MulAssign => Self::MulAssign,
            gosyn::Operator::QuoAssign => Self::QuoAssign,
            gosyn::Operator::RemAssign => Self::RemAssign,
            gosyn::Operator::AndAssign => Self::AndAssign,
            gosyn::Operator::OrAssign => Self::OrAssign,
            gosyn::Operator::XorAssign => Self::XorAssign,
            gosyn::Operator::ShlAssign => Self::ShlAssign,
            gosyn::Operator::ShrAssign => Self::ShrAssign,
            gosyn::Operator::AndNotAssign => Self::AndNotAssign,
            gosyn::Operator::AndAnd => Self::AndAnd,
            gosyn::Operator::OrOr => Self::OrOr,
            gosyn::Operator::Arrow => Self::Arrow,
            gosyn::Operator::Inc => Self::Inc,
            gosyn::Operator::Dec => Self::Dec,
            gosyn::Operator::Equal => Self::Equal,
            gosyn::Operator::Less => Self::Less,
            gosyn::Operator::Greater => Self::Greater,
            gosyn::Operator::Assign => Self::Assign,
            gosyn::Operator::Not => Self::Not,
            gosyn::Operator::Tiled => Self::Tiled,
            gosyn::Operator::NotEqual => Self::NotEqual,
            gosyn::Operator::LessEqual => Self::LessEqual,
            gosyn::Operator::GreaterEqual => Self::GreaterEqual,
            gosyn::Operator::Define => Self::Define,
            gosyn::Operator::DotDotDot => Self::DotDotDot,
            gosyn::Operator::ParenLeft => Self::ParenLeft,
            gosyn::Operator::ParenRight => Self::ParenRight,
            gosyn::Operator::BarackLeft => Self::BarackLeft,
            gosyn::Operator::BarackRight => Self::BarackRight,
            gosyn::Operator::BraceLeft => Self::BraceLeft,
            gosyn::Operator::BraceRight => Self::BraceRight,
            gosyn::Operator::Comma => Self::Comma,
            gosyn::Operator::Colon => Self::Colon,
            gosyn::Operator::Dot => Self::Dot,
            gosyn::Operator::SemiColon => Self::SemiColon,
            gosyn::Operator::TypeAssert => Self::TypeAssert,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug, Hash, EnumString, IntoStaticStr)]
pub enum Keyword {
    #[strum(serialize = "break")]
    Break,
    #[strum(serialize = "case")]
    Case,
    #[strum(serialize = "chan")]
    Chan,
    #[strum(serialize = "const")]
    Const,
    #[strum(serialize = "continue")]
    Continue,

    #[strum(serialize = "default")]
    Default,
    #[strum(serialize = "defer")]
    Defer,
    #[strum(serialize = "else")]
    Else,
    #[strum(serialize = "fallthrough")]
    FallThrough,
    #[strum(serialize = "for")]
    For,

    #[strum(serialize = "func")]
    Func,
    #[strum(serialize = "go")]
    Go,
    #[strum(serialize = "goto")]
    Goto,
    #[strum(serialize = "if")]
    If,
    #[strum(serialize = "import")]
    Import,

    #[strum(serialize = "interface")]
    Interface,
    #[strum(serialize = "map")]
    Map,
    #[strum(serialize = "package")]
    Package,
    #[strum(serialize = "range")]
    Range,
    #[strum(serialize = "return")]
    Return,

    #[strum(serialize = "select")]
    Select,
    #[strum(serialize = "struct")]
    Struct,
    #[strum(serialize = "switch")]
    Switch,
    #[strum(serialize = "type")]
    Type,
    #[strum(serialize = "var")]
    Var,
}

impl From<gosyn::Keyword> for Keyword {
    fn from(value: gosyn::Keyword) -> Self {
        match value {
            gosyn::Keyword::Break => Self::Break,
            gosyn::Keyword::Case => Self::Case,
            gosyn::Keyword::Chan => Self::Chan,
            gosyn::Keyword::Const => Self::Const,
            gosyn::Keyword::Continue => Self::Continue,
            gosyn::Keyword::Default => Self::Default,
            gosyn::Keyword::Defer => Self::Defer,
            gosyn::Keyword::Else => Self::Else,
            gosyn::Keyword::FallThrough => Self::FallThrough,
            gosyn::Keyword::For => Self::For,
            gosyn::Keyword::Func => Self::Func,
            gosyn::Keyword::Go => Self::Go,
            gosyn::Keyword::Goto => Self::Goto,
            gosyn::Keyword::If => Self::If,
            gosyn::Keyword::Import => Self::Import,
            gosyn::Keyword::Interface => Self::Interface,
            gosyn::Keyword::Map => Self::Map,
            gosyn::Keyword::Package => Self::Package,
            gosyn::Keyword::Range => Self::Range,
            gosyn::Keyword::Return => Self::Return,
            gosyn::Keyword::Select => Self::Select,
            gosyn::Keyword::Struct => Self::Struct,
            gosyn::Keyword::Switch => Self::Switch,
            gosyn::Keyword::Type => Self::Type,
            gosyn::Keyword::Var => Self::Var,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug, Hash)]
pub enum LitKind {
    Ident,
    String,
    Integer,
    Float,
    Imag,
    Char,
}

impl From<gosyn::LitKind> for LitKind {
    fn from(value: gosyn::LitKind) -> Self {
        match value {
            gosyn::LitKind::Ident => Self::Ident,
            gosyn::LitKind::String => Self::String,
            gosyn::LitKind::Integer => Self::Integer,
            gosyn::LitKind::Float => Self::Float,
            gosyn::LitKind::Imag => Self::Imag,
            gosyn::LitKind::Char => Self::Char,
        }
    }
}
