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
use neon_nir::{
    BinaryOp, Constant, ConvertOp, FieldIndex, FloatPredicate, HeapType, HeapTypeId, IntPredicate,
    SourceLocation, Type,
};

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
    /// The managed types, which [`HeapTypeId`] refers to by position. Only those
    /// that the program uses become part of the module.
    pub heap_types: Vec<HeapType>,
    /// The global variables, which [`GlobalIndex`] refers to by position.
    pub globals: Vec<Global>,
    /// The functions to run when the program starts, in order. They take and
    /// return nothing. Empty if the program cannot be run.
    pub entry: Vec<FunctionIndex>,
}

/// The position of a function in [`Program::functions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionIndex(pub usize);

/// The position of a variable in [`Program::globals`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlobalIndex(pub usize);

/// A global variable.
#[derive(Debug, Clone, PartialEq)]
pub struct Global {
    /// The name, unique within the program.
    pub name: String,
    /// The value when the program starts, which also determines the type.
    pub initial: Constant,
}

/// The position of a variable in [`Function::locals`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub usize);

/// Identifies a loop or [`Switch`] within its function, for `break` and
/// `continue`.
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
    /// Chooses between lists of statements by value.
    Switch(Switch),
    /// Leaves a surrounding loop or switch.
    Break(LoopId),
    /// Starts the next iteration of a surrounding loop.
    Continue(LoopId),
    /// Marks a place that control never reaches, such as after a call that does not
    /// return.
    Unreachable,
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

/// A choice between cases. After the statements of one, those of the next run,
/// unless a `break` prevents it.
#[derive(Debug, Clone, PartialEq)]
pub struct Switch {
    /// The identifier that `break` uses.
    pub id: LoopId,
    /// The integer to compare with the labels.
    pub value: Expression,
    /// The cases.
    pub cases: Vec<Case>,
}

/// A case of a [`Switch`].
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// The values that lead here, of the type of the switch's value.
    pub labels: Vec<Constant>,
    /// Whether values that no case lists lead here.
    pub is_default: bool,
    /// The statements.
    pub body: Vec<Statement>,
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
    /// The value of a global variable.
    Global(GlobalIndex),
    /// Assigns a global variable and produces its new value.
    AssignGlobal(GlobalIndex, Box<Expression>),
    /// Reads a global variable, assigns it and produces the value read.
    ExchangeGlobal(GlobalIndex, Box<Expression>),
    /// Runs statements and then evaluates an expression. The statements must not
    /// always leave the sequence.
    Sequence(Vec<Statement>, Box<Expression>),
    /// The index of an object's type, as an `i32`. The reference must not be null.
    TypeOf(Box<Expression>),
    /// The index that `TypeOf` produces for objects of a type.
    TypeIndex(HeapTypeId),
    /// Whether a reference is not null and refers to an object of a type or one of
    /// its subtypes.
    InstanceOf(HeapTypeId, Box<Expression>),
    /// Changes the type of a reference to that of the expression. It must be null or
    /// refer to an object of that type or one of its subtypes.
    Cast(Box<Expression>),
    /// Creates an object with fields that are zero or null.
    NewObject(HeapTypeId),
    /// A field of an object, which must not be null.
    GetField(Box<Expression>, FieldIndex),
    /// Assigns a field of an object, which must not be null, and produces its new
    /// value.
    SetField(Box<Expression>, FieldIndex, Box<Expression>),
    /// Creates an array with elements that are zero or null. The length is an `i64`
    /// that must not be negative.
    NewArray(HeapTypeId, Box<Expression>),
    /// A constant array, as in [`InstructionKind::DataArray`].
    ///
    /// [`InstructionKind::DataArray`]: neon_nir::InstructionKind::DataArray
    DataArray(HeapTypeId, Vec<u8>),
    /// The length of an array, as an `i64`. The array must not be null.
    ArrayLength(Box<Expression>),
    /// An element of an array. The array must not be null, and the index, an `i64`,
    /// must be within bounds.
    ArrayGet(Box<Expression>, Box<Expression>),
    /// Assigns an element of an array and produces its new value. The rules for
    /// `ArrayGet` apply.
    ArraySet(Box<Expression>, Box<Expression>, Box<Expression>),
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
    /// Compares integers, `bool`s, or the identity of references.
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
    /// Calls a runtime function.
    RuntimeCall(&'static RuntimeFunction, Vec<Expression>),
}
