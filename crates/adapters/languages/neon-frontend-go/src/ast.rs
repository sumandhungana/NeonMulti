//! The syntax tree.

use std::rc::Rc;

use crate::error::Position;
use crate::number::Number;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) text: String,
    pub(crate) position: Position,
}

#[derive(Debug)]
pub(crate) struct File {
    pub(crate) imports: Vec<Import>,
    pub(crate) constants: Vec<ConstantSpec>,
    pub(crate) functions: Vec<Function>,
}

#[derive(Debug)]
pub(crate) struct Import {
    /// The name to use instead of the package's own.
    pub(crate) name: Option<Name>,
    pub(crate) path: String,
    pub(crate) position: Position,
}

#[derive(Debug)]
pub(crate) struct Function {
    pub(crate) name: Name,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) result: Option<Parameter>,
    pub(crate) body: Vec<Statement>,
    /// Where the closing brace is.
    pub(crate) end: Position,
}

/// A parameter or result.
#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) name: Option<Name>,
    pub(crate) ty: Name,
}

/// `names type = values` within `const`. Declarations without values share those of the
/// previous one.
#[derive(Debug)]
pub(crate) struct ConstantSpec {
    pub(crate) names: Vec<Name>,
    pub(crate) source: Rc<ConstantSource>,
    /// The value of `iota`.
    pub(crate) index: usize,
}

#[derive(Debug)]
pub(crate) struct ConstantSource {
    pub(crate) ty: Option<Name>,
    pub(crate) values: Vec<Expression>,
}

/// `names type = values` within `var`.
#[derive(Debug)]
pub(crate) struct VariableSpec {
    pub(crate) names: Vec<Name>,
    pub(crate) ty: Option<Name>,
    pub(crate) values: Vec<Expression>,
}

#[derive(Debug)]
pub(crate) struct Statement {
    pub(crate) position: Position,
    pub(crate) kind: StatementKind,
}

#[derive(Debug)]
pub(crate) enum StatementKind {
    Empty,
    Expression(Expression),
    Constants(Vec<ConstantSpec>),
    Variables(Vec<VariableSpec>),
    /// `targets := values`
    Define(Vec<Expression>, Vec<Expression>),
    /// `targets = values`
    Assign(Vec<Expression>, Vec<Expression>),
    /// `target op= value`, or `target++` with the value 1
    Update(Expression, BinaryOp, Expression),
    Block(Vec<Statement>),
    If(Box<If>),
    For(Box<For>),
    Switch(Box<Switch>),
    Labeled(Name, Box<Statement>),
    Break(Option<Name>),
    Continue(Option<Name>),
    Fallthrough,
    Return(Vec<Expression>),
}

#[derive(Debug)]
pub(crate) struct If {
    pub(crate) init: Option<Statement>,
    pub(crate) condition: Expression,
    pub(crate) then_body: Vec<Statement>,
    /// A block or another `if`.
    pub(crate) otherwise: Option<Statement>,
}

#[derive(Debug)]
pub(crate) struct For {
    pub(crate) init: Option<Statement>,
    pub(crate) condition: Option<Expression>,
    pub(crate) post: Option<Statement>,
    pub(crate) body: Vec<Statement>,
}

#[derive(Debug)]
pub(crate) struct Switch {
    pub(crate) init: Option<Statement>,
    pub(crate) tag: Option<Expression>,
    pub(crate) clauses: Vec<Clause>,
}

#[derive(Debug)]
pub(crate) struct Clause {
    /// Empty for `default`.
    pub(crate) values: Vec<Expression>,
    pub(crate) body: Vec<Statement>,
}

#[derive(Debug)]
pub(crate) struct Expression {
    pub(crate) position: Position,
    pub(crate) kind: ExpressionKind,
    /// How deeply expressions nest in this one.
    pub(crate) height: usize,
}

#[derive(Debug)]
pub(crate) enum ExpressionKind {
    Name(String),
    Literal(Literal),
    /// An expression in parentheses.
    Group(Box<Expression>),
    Unary(UnaryOp, Box<Expression>),
    Binary(BinaryOp, Box<Expression>, Box<Expression>),
    Call(Box<Expression>, Vec<Expression>),
    /// `expression.name`
    Select(Box<Expression>, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Literal {
    Integer(Number),
    Float(Number),
    Rune(char),
    Text(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Plus,
    Negate,
    Not,
    Complement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    BitAnd,
    BitOr,
    BitXor,
    BitAndNot,
    ShiftLeft,
    ShiftRight,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    And,
    Or,
}

impl BinaryOp {
    pub(crate) const fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Equal
                | Self::NotEqual
                | Self::Less
                | Self::LessOrEqual
                | Self::Greater
                | Self::GreaterOrEqual
        )
    }

    pub(crate) const fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Remainder => "%",
            Self::BitAnd => "&",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::BitAndNot => "&^",
            Self::ShiftLeft => "<<",
            Self::ShiftRight => ">>",
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
            Self::And => "&&",
            Self::Or => "||",
        }
    }
}
