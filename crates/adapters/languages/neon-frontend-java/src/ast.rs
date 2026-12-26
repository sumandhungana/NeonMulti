//! The abstract syntax tree.

use crate::error::Position;
use crate::types::JavaType;

#[derive(Debug)]
pub(crate) struct Class {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) fields: Vec<Field>,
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
    /// `None` for a native method, which only the library has.
    pub(crate) body: Option<Vec<Statement>>,
}

impl Method {
    /// Whether a program can start with this method.
    pub(crate) fn is_main(&self) -> bool {
        self.name == "main"
            && self.is_public
            && self.result.is_none()
            && matches!(&self.parameters[..], [parameter] if Some(parameter.ty) == JavaType::String.array())
    }
}

/// A static field.
#[derive(Debug)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_private: bool,
    pub(crate) is_final: bool,
    pub(crate) ty: JavaType,
    pub(crate) value: Option<Expression>,
}

#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_final: bool,
    pub(crate) ty: JavaType,
    /// Whether it was declared with `...`.
    pub(crate) is_variable: bool,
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
    ForEach(Box<ForEach>),
    Switch(Switch),
    /// Ends the surrounding switch expression with a value.
    Yield(Expression),
    Break(Option<String>),
    Continue(Option<String>),
    Return(Option<Expression>),
}

#[derive(Debug)]
pub(crate) struct Variable {
    pub(crate) name: String,
    /// The type, if it differs from that of the declaration, as in `int a, b[]`.
    pub(crate) ty: Option<JavaType>,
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

/// A loop over the elements of an array.
#[derive(Debug)]
pub(crate) struct ForEach {
    pub(crate) labels: Vec<String>,
    /// `None` for `var`.
    pub(crate) ty: Option<JavaType>,
    pub(crate) is_final: bool,
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) collection: Expression,
    pub(crate) body: Statement,
}

/// A `switch`, as a statement or an expression.
#[derive(Debug)]
pub(crate) struct Switch {
    pub(crate) value: Expression,
    /// Whether the cases use `->`. Then they do not continue into the next one,
    /// and an expression as the body of a case is a `yield` if the switch is an
    /// expression.
    pub(crate) has_arrows: bool,
    pub(crate) cases: Vec<Case>,
}

#[derive(Debug)]
pub(crate) struct Case {
    pub(crate) position: Position,
    pub(crate) labels: Vec<Expression>,
    pub(crate) is_default: bool,
    pub(crate) body: Vec<Statement>,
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
    /// Names separated by dots: a variable, a field of a class, or either with
    /// members of its value.
    Name(Vec<String>),
    /// A member of a value that is not just named.
    Member(Box<Expression>, String),
    /// An element of an array.
    Index(Box<Expression>, Box<Expression>),
    Call {
        qualifier: Vec<String>,
        name: String,
        arguments: Vec<Expression>,
    },
    /// A method of a value that is not just named.
    MethodCall {
        receiver: Box<Expression>,
        name: String,
        arguments: Vec<Expression>,
    },
    /// `new` with the type of the array and the lengths of its first dimensions.
    NewArray(JavaType, Vec<Expression>),
    /// `{a, b}`, with the type if it follows `new`.
    Elements(Option<JavaType>, Vec<Expression>),
    Unary(UnaryOp, Box<Expression>),
    Binary(BinaryOp, Box<Expression>, Box<Expression>),
    /// `target = value`, or `target op= value`.
    Assign {
        /// A `Name` or `Index`.
        target: Box<Expression>,
        op: Option<BinaryOp>,
        value: Box<Expression>,
    },
    /// `++` or `--`, before or after a variable.
    Step {
        /// A `Name` or `Index`.
        target: Box<Expression>,
        is_increment: bool,
        is_prefix: bool,
    },
    Cast(JavaType, Box<Expression>),
    Conditional(Box<Expression>, Box<Expression>, Box<Expression>),
    Switch(Box<Switch>),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Literal {
    Boolean(bool),
    Char(u16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    /// UTF-16 code units, which need not be valid text.
    Text(Vec<u16>),
    Null,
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
