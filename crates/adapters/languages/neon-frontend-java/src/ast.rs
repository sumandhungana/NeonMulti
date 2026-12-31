//! The abstract syntax tree.

use std::sync::Arc;

use crate::bytecode::Code;
use crate::error::{JavaError, Position};
use crate::types::JavaType;

/// A source file.
#[derive(Debug)]
pub(crate) struct File {
    /// The names of the package, separated by dots in the source.
    pub(crate) package: Vec<String>,
    pub(crate) imports: Vec<Import>,
    pub(crate) classes: Vec<Class>,
    /// The annotations whose names have no meaning to the compiler.
    pub(crate) annotations: Vec<(Position, Vec<String>)>,
    /// Whether the file belongs to a library that the program uses. Only what the program needs
    /// of it has to be supported.
    pub(crate) is_dependency: bool,
    /// Why nothing in the file can be used, and the class that it is for.
    pub(crate) failure: Option<(String, JavaError)>,
    /// The name for stack traces, if it is not that of the file itself.
    pub(crate) trace_name: Option<String>,
}

/// An `import`, which makes a class or, with `static`, members of one visible by their names.
#[derive(Debug)]
pub(crate) struct Import {
    pub(crate) position: Position,
    /// The names separated by dots, without the `*`.
    pub(crate) path: Vec<String>,
    pub(crate) is_static: bool,
    /// Whether it ends with `*`.
    pub(crate) is_for_all: bool,
}

/// Which code can use a class or member, starting with the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Access {
    Private,
    /// The package, which is what no modifier means.
    Package,
    /// The package and subclasses.
    Protected,
    Public,
}

/// A type as it is written.
#[derive(Debug, Clone)]
pub(crate) struct TypeName {
    pub(crate) position: Position,
    pub(crate) base: BaseType,
    /// The type arguments, or an empty list for `<>`.
    pub(crate) arguments: Option<Vec<TypeArgument>>,
    /// The class around it if that has type arguments, as in `Outer<A>.Inner`.
    pub(crate) outer: Option<Box<TypeName>>,
    /// How many `[]` follow.
    pub(crate) dimensions: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum TypeArgument {
    Type(TypeName),
    /// `?`
    Any,
    Extends(TypeName),
    Super(TypeName),
}

/// The declaration of a type variable.
#[derive(Debug)]
pub(crate) struct TypeParameter {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) bounds: Vec<TypeName>,
}

#[derive(Debug, Clone)]
pub(crate) enum BaseType {
    /// A primitive type or `String`.
    Basic(JavaType),
    /// Names separated by dots.
    Class(Vec<String>),
    /// The name of a class in bytecode, such as `java/util/Map$Entry`.
    Compiled(String),
}

#[derive(Debug)]
pub(crate) struct Class {
    /// The name, unique in the class around it: for classes within methods, it begins with a
    /// number, which is all there is for anonymous ones.
    pub(crate) name: String,
    /// The name that the program uses, or nothing.
    pub(crate) simple_name: String,
    /// Whether objects belong to one of the class around it.
    pub(crate) is_inner: bool,
    /// The name of the variable for what a class within a method uses from there.
    pub(crate) environment: String,
    pub(crate) position: Position,
    pub(crate) form: ClassForm,
    pub(crate) access: Access,
    pub(crate) type_parameters: Vec<TypeParameter>,
    pub(crate) is_interface: bool,
    pub(crate) is_abstract: bool,
    pub(crate) is_final: bool,
    /// Whether only some classes may extend it.
    pub(crate) is_sealed: bool,
    /// Whether it is `non-sealed`.
    pub(crate) is_open: bool,
    /// The classes after `permits`. Without any, a sealed class permits those in its file.
    pub(crate) permits: Vec<TypeName>,
    pub(crate) superclass: Option<TypeName>,
    pub(crate) interfaces: Vec<TypeName>,
    pub(crate) fields: Vec<Field>,
    pub(crate) static_blocks: Vec<Block>,
    /// Code that runs when an object is created.
    pub(crate) instance_blocks: Vec<Block>,
    pub(crate) constructors: Vec<Constructor>,
    pub(crate) methods: Vec<Method>,
    pub(crate) nested: Vec<Class>,
}

/// What a class was declared as. The parser adds the members that enums and records
/// have without declaring them.
#[derive(Debug)]
pub(crate) enum ClassForm {
    /// A class or interface.
    Plain,
    Enum,
    /// The body of an enum constant, which is a subclass of the enum around it.
    ConstantBody,
    Record(Box<Record>),
    /// A class that is declared within a method.
    Local {
        /// The position of the method around it, if there is one.
        method: Option<usize>,
        /// Whether there is no object of the class around it.
        is_static: bool,
    },
    /// The body after `new T(...)`. The type is the superclass, even if it is an interface.
    Anonymous {
        /// The position of the method around it, if there is one.
        method: Option<usize>,
        /// Whether there is no object of the class around it.
        is_static: bool,
    },
}

/// What is special about a record.
#[derive(Debug)]
pub(crate) struct Record {
    pub(crate) components: Vec<Parameter>,
    /// The constructor to use unless the record declares one with the same types.
    pub(crate) constructor: Constructor,
}

/// Code between braces among the members of a class.
#[derive(Debug)]
pub(crate) struct Block {
    pub(crate) position: Position,
    /// How many of the class's fields are declared before it.
    pub(crate) field_count: usize,
    pub(crate) body: Vec<Statement>,
}

#[derive(Debug)]
pub(crate) struct Method {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) access: Access,
    pub(crate) is_static: bool,
    pub(crate) is_abstract: bool,
    pub(crate) is_final: bool,
    /// Where `@Override` is, if the method has it.
    pub(crate) override_position: Option<Position>,
    pub(crate) type_parameters: Vec<TypeParameter>,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) result: Option<TypeName>,
    pub(crate) throws: Vec<TypeName>,
    /// `None` for an abstract method, or a native one, which only the library has.
    pub(crate) body: Option<Vec<Statement>>,
    /// Why the body is not known. This only happens in dependencies.
    pub(crate) problem: Option<JavaError>,
}

impl Class {
    pub(crate) const fn is_enum(&self) -> bool {
        matches!(self.form, ClassForm::Enum)
    }

    pub(crate) const fn is_anonymous(&self) -> bool {
        matches!(self.form, ClassForm::Anonymous { .. })
    }

    /// Whether the class is declared within a method and can use its variables.
    pub(crate) const fn is_in_method(&self) -> bool {
        matches!(
            self.form,
            ClassForm::Anonymous { .. } | ClassForm::Local { .. }
        )
    }

    pub(crate) const fn is_constant_body(&self) -> bool {
        matches!(self.form, ClassForm::ConstantBody)
    }

    pub(crate) fn record(&self) -> Option<&Record> {
        match &self.form {
            ClassForm::Record(record) => Some(record),
            _ => None,
        }
    }
}

impl Method {
    /// Whether a program can start with this method.
    pub(crate) fn is_main(&self) -> bool {
        self.name == "main"
            && self.access == Access::Public
            && self.result.is_none()
            && self.is_static
            && matches!(&self.parameters[..], [parameter]
                if matches!(parameter.ty.base, BaseType::Basic(JavaType::String))
                    && parameter.ty.dimensions == 1)
    }
}

/// A constructor.
#[derive(Debug)]
pub(crate) struct Constructor {
    pub(crate) position: Position,
    pub(crate) access: Access,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) throws: Vec<TypeName>,
    pub(crate) body: Vec<Statement>,
    /// Why the body is not known. This only happens in dependencies.
    pub(crate) problem: Option<JavaError>,
}

/// A field.
#[derive(Debug)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) access: Access,
    pub(crate) is_final: bool,
    pub(crate) is_static: bool,
    pub(crate) ty: TypeName,
    pub(crate) value: Option<Expression>,
}

#[derive(Debug, Clone)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_final: bool,
    pub(crate) ty: TypeName,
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
    /// The declaration of a class, given its unique name.
    Class(String),
    Declare {
        /// `None` for `var`.
        ty: Option<TypeName>,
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
    /// `this(...)` or `super(...)` at the start of a constructor.
    ConstructorCall {
        is_super: bool,
        arguments: Vec<Expression>,
    },
    /// Ends the surrounding switch expression with a value.
    Yield(Expression),
    Break(Option<String>),
    Continue(Option<String>),
    Return(Option<Expression>),
    Throw(Expression),
    Try(Box<Try>),
    /// `assert condition : message`
    Assert(Expression, Option<Expression>),
    /// The whole body of a method in bytecode.
    Compiled(Arc<Code>),
}

/// A `try` with at least one `catch` or a `finally`.
#[derive(Debug)]
pub(crate) struct Try {
    pub(crate) body: Vec<Statement>,
    pub(crate) catches: Vec<Catch>,
    pub(crate) finally: Option<Vec<Statement>>,
}

#[derive(Debug)]
pub(crate) struct Catch {
    /// The alternatives, at least one.
    pub(crate) types: Vec<TypeName>,
    pub(crate) is_final: bool,
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) body: Vec<Statement>,
}

#[derive(Debug)]
pub(crate) struct Variable {
    pub(crate) name: String,
    /// The type, if it differs from that of the declaration, as in `int a, b[]`.
    pub(crate) ty: Option<TypeName>,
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
    pub(crate) ty: Option<TypeName>,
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
    pub(crate) patterns: Vec<Pattern>,
    /// The condition after `when`.
    pub(crate) guard: Option<Expression>,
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
        type_arguments: Vec<TypeName>,
        name: String,
        arguments: Vec<Expression>,
    },
    /// A method of a value that is not just named.
    MethodCall {
        receiver: Box<Expression>,
        type_arguments: Vec<TypeName>,
        name: String,
        arguments: Vec<Expression>,
    },
    This,
    /// `super` in front of a field: the object as one of its superclass.
    Super,
    /// `new` with the arguments of the constructor.
    New(TypeName, Vec<Expression>),
    /// `new` with a class body, given the name of the nested class for it.
    NewAnonymous {
        ty: TypeName,
        arguments: Vec<Expression>,
        class: String,
    },
    /// `outer.new Inner(...)`
    QualifiedNew {
        outer: Box<Expression>,
        ty: TypeName,
        arguments: Vec<Expression>,
    },
    /// The object around that of an inner class, as in `Outer.this`.
    OuterThis(Vec<String>),
    /// `Name.class`. Without a name, it is the class around it.
    ClassLiteral(Option<TypeName>),
    Lambda(Box<Lambda>),
    MethodReference(Box<MethodReference>),
    /// `new` with the type of the array and the lengths of its first dimensions.
    NewArray(TypeName, Vec<Expression>),
    /// `{a, b}`, with the type if it follows `new`.
    Elements(Option<TypeName>, Vec<Expression>),
    Unary(UnaryOp, Box<Expression>),
    Binary(BinaryOp, Box<Expression>, Box<Expression>),
    /// `target = value`, or `target op= value`.
    Assign {
        /// A `Name`, `Member` or `Index`.
        target: Box<Expression>,
        op: Option<BinaryOp>,
        value: Box<Expression>,
    },
    /// `++` or `--`, before or after a variable.
    Step {
        /// A `Name`, `Member` or `Index`.
        target: Box<Expression>,
        is_increment: bool,
        is_prefix: bool,
    },
    Cast(TypeName, Box<Expression>),
    Conditional(Box<Expression>, Box<Expression>, Box<Expression>),
    /// `value instanceof pattern`.
    InstanceOf {
        value: Box<Expression>,
        pattern: Pattern,
    },
    /// `super.name(...)`.
    SuperCall {
        name: String,
        arguments: Vec<Expression>,
    },
    Switch(Box<Switch>),
    /// The initial value of the field for an enum constant.
    EnumConstant {
        name: String,
        ordinal: i32,
        arguments: Vec<Expression>,
        /// The name of the nested class for its body, if it has one.
        body: Option<String>,
    },
}

#[derive(Debug)]
pub(crate) struct Lambda {
    /// The position among the lambda expressions of the class, where inner ones come first.
    pub(crate) number: usize,
    pub(crate) parameters: Vec<LambdaParameter>,
    pub(crate) body: LambdaBody,
}

#[derive(Debug)]
pub(crate) struct LambdaParameter {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_final: bool,
    /// `None` if it has to be inferred.
    pub(crate) ty: Option<TypeName>,
}

#[derive(Debug)]
pub(crate) enum LambdaBody {
    Expression(Expression),
    Block(Vec<Statement>),
}

/// `qualifier::name`, or `qualifier::new` without a name.
#[derive(Debug)]
pub(crate) struct MethodReference {
    pub(crate) qualifier: Qualifier,
    pub(crate) type_arguments: Vec<TypeName>,
    pub(crate) name: Option<String>,
}

#[derive(Debug)]
pub(crate) enum Qualifier {
    /// A value, or the name of a class.
    Expression(Expression),
    Type(TypeName),
    Super,
}

/// What a value is compared to, and the variables for its parts.
#[derive(Debug)]
pub(crate) enum Pattern {
    /// A type, perhaps with a variable for the converted value. Without a type, within records
    /// only, everything matches.
    Type {
        ty: Option<TypeName>,
        binding: Option<Binding>,
    },
    /// A record whose components match patterns.
    Record {
        position: Position,
        ty: TypeName,
        components: Vec<Pattern>,
    },
}

#[derive(Debug)]
pub(crate) struct Binding {
    pub(crate) name: String,
    pub(crate) position: Position,
    pub(crate) is_final: bool,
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
