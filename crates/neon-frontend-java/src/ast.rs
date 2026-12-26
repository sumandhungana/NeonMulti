//! The abstract syntax tree.

use crate::error::Position;
use crate::types::JavaType;

#[derive(Debug)]
pub(crate) struct Class {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) methods: Vec<Method>,
}

#[derive(Debug)]
pub(crate) struct Method {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_public: bool,
    pub(crate) is_private: bool,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) result: Option<JavaType>,
    pub(crate) body: Vec<Statement>,
}

#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_final: bool,
    /// `None` for `String[]`, which only `main` may use.
    pub(crate) ty: Option<JavaType>,
}

#[derive(Debug)]
pub(crate) struct Statement {
    pub(crate) position: Position,
    pub(crate) kind: StatementKind,
}

#[derive(Debug)]
pub(crate) enum StatementKind {
    Empty,
    Declare {
        /// `None` for `var`.
        ty: Option<JavaType>,
        is_final: bool,
        variables: Vec<Variable>,
    },
    Expression(Expression),
    Block(Vec<Statement>),
    If {
        condition: Expression,
        then_body: Box<Statement>,
        else_body: Option<Box<Statement>>,
    },
    Loop(Box<Loop>),
    Break(Option<String>),
    Continue(Option<String>),
    Return(Option<Expression>),
}

#[derive(Debug)]
pub(crate) struct Variable {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) value: Option<Expression>,
}

/// Any of the loop statements.
#[derive(Debug)]
pub(crate) struct Loop {
    pub(crate) labels: Vec<String>,
    pub(crate) initializers: Vec<Statement>,
    pub(crate) condition: Option<Expression>,
    pub(crate) is_condition_last: bool,
    pub(crate) update: Vec<Expression>,
    pub(crate) body: Statement,
}

#[derive(Debug)]
pub(crate) struct Expression {
    pub(crate) position: Position,
    pub(crate) kind: ExpressionKind,
    /// The height of the tree, which the parser limits.
    pub(crate) depth: usize,
}

#[derive(Debug)]
pub(crate) enum ExpressionKind {
    Literal(Literal),
    Name(String),
    Call {
        qualifier: Vec<String>,
        name: String,
        arguments: Vec<Expression>,
    },
    Unary(UnaryOp, Box<Expression>),
    Binary(BinaryOp, Box<Expression>, Box<Expression>),
    /// `name = value`, or `name op= value`.
    Assign {
        name: String,
        op: Option<BinaryOp>,
        value: Box<Expression>,
    },
    /// `++` or `--`, before or after a variable.
    Step {
        name: String,
        is_increment: bool,
        is_prefix: bool,
    },
    Cast(JavaType, Box<Expression>),
    Conditional(Box<Expression>, Box<Expression>, Box<Expression>),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Literal {
    Boolean(bool),
    Char(u16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Plus,
    Minus,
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
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    BitAnd,
    BitOr,
    BitXor,
    And,
    Or,
}
