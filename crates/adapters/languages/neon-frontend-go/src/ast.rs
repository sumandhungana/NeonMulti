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
    pub(crate) variables: Vec<VariableSpec>,
    pub(crate) types: Vec<TypeSpec>,
    /// Functions and methods.
    pub(crate) functions: Vec<Function>,
    /// Whether anything uses `defer`.
    pub(crate) has_defer: bool,
    /// Whether it starts goroutines anywhere.
    pub(crate) has_go: bool,
}

/// `name type` or `name = type` within `type`.
#[derive(Debug)]
pub(crate) struct TypeSpec {
    pub(crate) name: Name,
    /// What a generic type depends on.
    pub(crate) parameters: Vec<TypeParameter>,
    /// Whether it is another name for the same type.
    pub(crate) is_alias: bool,
    pub(crate) ty: Type,
}

/// A type that a generic type or function leaves open.
#[derive(Debug)]
pub(crate) struct TypeParameter {
    pub(crate) name: Name,
    /// An interface.
    pub(crate) constraint: Type,
}

#[derive(Debug, Clone)]
pub(crate) struct Type {
    pub(crate) position: Position,
    pub(crate) kind: TypeKind,
}

#[derive(Debug, Clone)]
pub(crate) enum TypeKind {
    Name(String),
    /// `[]element`
    Slice(Rc<Type>),
    /// `[length]element`, or `[...]element` without a length
    Array(Option<Rc<Expression>>, Rc<Type>),
    /// `*target`
    Pointer(Rc<Type>),
    Function(Rc<Signature>),
    Structure(Rc<Vec<Field>>),
    Interface(Rc<Vec<InterfaceElement>>),
    /// `map[key]value`
    Map(Rc<Type>, Rc<Type>),
    /// `chan element`, `<-chan element` or `chan<- element`
    Channel(Direction, Rc<Type>),
    /// `name[types]`
    Generic(String, Rc<Vec<Type>>),
}

/// What can be done with a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Both,
    Send,
    Receive,
}

#[derive(Debug)]
pub(crate) enum InterfaceElement {
    Method(Name, Signature),
    /// Another interface whose methods belong to this one.
    Embedded(Type),
    /// Types, some of them written with `~`, which stands for all types defined as this one.
    Union(Vec<(bool, Type)>),
}

/// Fields that are declared together.
#[derive(Debug)]
pub(crate) struct Field {
    /// The name of an embedded field is that of its type.
    pub(crate) names: Vec<Name>,
    pub(crate) ty: Type,
    pub(crate) is_embedded: bool,
    pub(crate) tag: Vec<u8>,
}

#[derive(Debug)]
pub(crate) struct Signature {
    pub(crate) parameters: Vec<Parameter>,
    /// Whether the last parameter takes any number of arguments. Its type is then that of a
    /// slice.
    pub(crate) is_variadic: bool,
    pub(crate) results: Vec<Parameter>,
}

#[derive(Debug)]
pub(crate) struct Import {
    /// The name to use instead of the package's own.
    pub(crate) name: Option<Name>,
    pub(crate) path: String,
    pub(crate) position: Position,
}

/// A function, method or function literal.
#[derive(Debug)]
pub(crate) struct Function {
    /// `func` for a literal.
    pub(crate) name: Name,
    pub(crate) receiver: Option<Parameter>,
    /// What a generic function depends on.
    pub(crate) type_parameters: Vec<TypeParameter>,
    pub(crate) signature: Signature,
    pub(crate) body: Vec<Statement>,
    /// Functions of the library without one are created by the compiler.
    pub(crate) has_body: bool,
    /// Whether it uses `defer` itself, not only in function literals.
    pub(crate) has_defer: bool,
    /// Where the closing brace is.
    pub(crate) end: Position,
}

/// A parameter or result.
#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) name: Option<Name>,
    pub(crate) ty: Type,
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
    pub(crate) ty: Option<Type>,
    pub(crate) values: Vec<Expression>,
}

/// `names type = values` within `var`.
#[derive(Debug)]
pub(crate) struct VariableSpec {
    pub(crate) names: Vec<Name>,
    pub(crate) ty: Option<Type>,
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
    Types(Vec<TypeSpec>),
    /// `targets := values`
    Define(Vec<Expression>, Vec<Expression>),
    /// `targets = values`
    Assign(Vec<Expression>, Vec<Expression>),
    /// `target op= value`, or `target++` with the value 1
    Update(Expression, BinaryOp, Expression),
    Block(Vec<Statement>),
    If(Box<If>),
    For(Box<For>),
    /// The part of a `for` statement before its body.
    Range(Box<Range>),
    Switch(Box<Switch>),
    TypeSwitch(Box<TypeSwitch>),
    Defer(Expression),
    Go(Expression),
    /// `channel <- value`
    Send(Expression, Expression),
    /// Without clauses, it waits forever.
    Select(Vec<SelectClause>),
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
pub(crate) struct Range {
    pub(crate) targets: Vec<Expression>,
    /// Whether the targets are new variables.
    pub(crate) is_definition: bool,
    pub(crate) value: Expression,
}

#[derive(Debug)]
pub(crate) struct For {
    /// A [`StatementKind::Range`] if the loop has one, and then nothing but a body.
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

/// `switch init; name := value.(type) { }`
#[derive(Debug)]
pub(crate) struct TypeSwitch {
    pub(crate) init: Option<Statement>,
    pub(crate) name: Option<Name>,
    pub(crate) value: Expression,
    /// The values are types or `nil`.
    pub(crate) clauses: Vec<Clause>,
}

#[derive(Debug)]
pub(crate) struct Clause {
    pub(crate) position: Position,
    /// Empty for `default`.
    pub(crate) values: Vec<Expression>,
    pub(crate) body: Vec<Statement>,
}

#[derive(Debug)]
pub(crate) struct SelectClause {
    pub(crate) position: Position,
    /// `None` for `default`.
    pub(crate) action: Option<Communication>,
    pub(crate) body: Vec<Statement>,
}

/// What a case of a `select` waits for.
#[derive(Debug)]
pub(crate) enum Communication {
    Send(Expression, Expression),
    /// The value is the channel. The targets get what is received, and whether it was sent.
    Receive(Range),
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
    /// A call, and whether the last argument stands for several, as in `f(a...)`
    Call(Box<Expression>, Vec<Expression>, bool),
    /// `list[index]`, or `name[type]`
    Index(Box<Expression>, Box<Expression>),
    /// `name[type, type]`
    Instance(Box<Expression>, Vec<Expression>),
    /// `list[low:high:limit]`
    Slice(Box<Expression>, [Option<Box<Expression>>; 3]),
    /// `type{elements}`
    Composite(Type, Vec<Element>),
    /// A type that does not consist of a name.
    Type(Type),
    /// `expression.name`
    Select(Box<Expression>, String),
    /// `&variable`
    Address(Box<Expression>),
    /// `*pointer`, which can also be a type
    Dereference(Box<Expression>),
    /// `<-channel`
    Receive(Box<Expression>),
    Function(Box<Function>),
    /// `value.(type)`, without a type in the head of a type switch
    Assert(Box<Expression>, Option<Type>),
}

/// `key: value` in a composite literal
#[derive(Debug)]
pub(crate) struct Element {
    pub(crate) key: Option<ElementValue>,
    pub(crate) value: ElementValue,
}

#[derive(Debug)]
pub(crate) enum ElementValue {
    Expression(Expression),
    /// Another composite literal, whose type follows from the outer one.
    Elements(Position, Vec<Element>),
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
