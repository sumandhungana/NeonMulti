//! High-level intermediate representation (HIR).
//!
//! HIR sits between a frontend's AST and NIR. Names and overloads are resolved,
//! every expression has a type and all conversions are explicit, but control flow
//! is still structured and local variables can still be assigned.
//!
//! It is shared by frontends: scalar operations are those of NIR, and whatever a
//! language adds to them, such as an error on division by zero, is spelled out by
//! the frontend. [`lower`] turns a program into NIR in SSA form.

mod lower;

use neon_abi::runtime::RuntimeFunction;
use neon_nir::{BinaryOp, Constant, ConvertOp, FloatPredicate, IntPredicate, SourceLocation, Type};

pub use lower::{LowerError, lower};

/// A complete program.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// The module name.
    pub name: String,
    /// The paths that [`SourceLocation::file`] refers to by position.
    pub source_files: Vec<String>,
    /// The functions, which [`FunctionIndex`] refers to by position.
    pub functions: Vec<Function>,
    /// The function the program starts with, which takes and returns nothing.
    pub entry: Option<FunctionIndex>,
}

/// The position of a function in [`Program::functions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionIndex(pub usize);

/// The position of a variable in [`Function::locals`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub usize);

/// Identifies a loop within its function, for `break` and `continue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LoopId(pub usize);

/// A function definition.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// The name, unique within the program and different from `main`.
    pub name: String,
    /// How many of the first locals are parameters.
    pub parameter_count: usize,
    /// All variables, including parameters.
    pub locals: Vec<Local>,
    /// The result type, or `None` if the function returns nothing.
    pub result: Option<Type>,
    /// The body.
    pub body: Vec<Statement>,
}

/// A local variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    /// The name, for readable output only.
    pub name: String,
    /// The type.
    pub ty: Type,
}

/// A statement.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// Begins the lifetime of a variable. Without an initial value, the frontend
    /// must make sure that it is assigned before it is read.
    Declare(LocalId, Option<Expression>),
    /// Evaluates an expression and ignores its value.
    Expression(Expression),
    /// Calls a runtime function that returns nothing.
    Runtime(&'static RuntimeFunction, Vec<Expression>),
    /// Runs statements in order.
    Block(Vec<Statement>),
    /// Chooses between two lists of statements.
    If {
        /// The `bool` that decides.
        condition: Expression,
        /// Runs if the condition is true.
        then_body: Vec<Statement>,
        /// Runs if the condition is false.
        else_body: Vec<Statement>,
    },
    /// Repeats statements.
    Loop(Loop),
    /// Leaves a surrounding loop.
    Break(LoopId),
    /// Starts the next iteration of a surrounding loop.
    Continue(LoopId),
    /// Returns from the function.
    Return(Option<Expression>),
}

/// A loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    /// The identifier that `break` and `continue` use.
    pub id: LoopId,
    /// The `bool` that keeps the loop running, or `None` to run until `break`.
    pub condition: Option<Expression>,
    /// Whether the condition is checked after each iteration instead of before.
    pub is_condition_last: bool,
    /// The statements to repeat.
    pub body: Vec<Statement>,
    /// Runs after each iteration, including those ended by `continue`.
    pub update: Vec<Statement>,
}

/// An expression with its type.
#[derive(Debug, Clone, PartialEq)]
pub struct Expression {
    /// The type, or `None` for a call that returns nothing.
    pub ty: Option<Type>,
    /// What to compute.
    pub kind: ExpressionKind,
    /// The source code the expression came from.
    pub location: Option<SourceLocation>,
}

/// What an expression computes. Operands are evaluated from left to right.
#[derive(Debug, Clone, PartialEq)]
pub enum ExpressionKind {
    /// A constant.
    Constant(Constant),
    /// The address of constant bytes.
    Data(Vec<u8>),
    /// The value of a variable.
    Local(LocalId),
    /// Assigns a variable and produces its new value.
    Assign(LocalId, Box<Expression>),
    /// Assigns a variable and produces its previous value.
    Exchange(LocalId, Box<Expression>),
    /// An arithmetic or bitwise operation.
    Binary(BinaryOp, Box<Expression>, Box<Expression>),
    /// An integer division or remainder that ends the program with a message if
    /// the divisor is zero.
    CheckedDivide {
        /// The division or remainder operation.
        op: BinaryOp,
        /// The dividend.
        lhs: Box<Expression>,
        /// The divisor.
        rhs: Box<Expression>,
        /// The message for a zero divisor.
        message: &'static str,
    },
    /// Flips the sign of a floating-point number.
    FloatNegate(Box<Expression>),
    /// Compares integers or `bool`s.
    CompareInt(IntPredicate, Box<Expression>, Box<Expression>),
    /// Compares floating-point numbers.
    CompareFloat(FloatPredicate, Box<Expression>, Box<Expression>),
    /// Converts to the type of the expression.
    Convert(ConvertOp, Box<Expression>),
    /// True if both operands are; evaluates the second only if the first is true.
    And(Box<Expression>, Box<Expression>),
    /// True if either operand is; evaluates the second only if the first is false.
    Or(Box<Expression>, Box<Expression>),
    /// Evaluates the second operand if the first is true, and the third otherwise.
    Conditional(Box<Expression>, Box<Expression>, Box<Expression>),
    /// Calls a function of the program.
    Call(FunctionIndex, Vec<Expression>),
}
