//! The classes of a program and of the library, with their fields and methods.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir::ExpressionKind;
use neon_hir::{self as hir, FunctionIndex, GlobalIndex};
use neon_nir::Constant;

use crate::ast;
use crate::check::MethodChecker;
use crate::error::JavaError;
use crate::types::JavaType;

/// The position of a class in [`Classes::list`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClassIndex(pub(crate) usize);

/// How a method is called.
pub(crate) enum Target {
    /// A method of the program.
    Function(FunctionIndex),
    /// A method of the library, which gets a function when it is first called.
    Library(Cell<Option<FunctionIndex>>),
    /// A function of the runtime.
    Runtime(&'static RuntimeFunction),
    /// An operation that the compiler generates.
    Intrinsic(Intrinsic),
}

/// An operation on strings that library code cannot express in Java.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Intrinsic {
    /// The length.
    Units,
    /// The code unit at a position within bounds.
    Unit,
}

pub(crate) struct Method<'a> {
    source: &'a ast::Method,
    pub(crate) parameters: Vec<JavaType>,
    pub(crate) result: Option<JavaType>,
    pub(crate) is_private: bool,
    /// Whether the last parameter takes any number of arguments.
    pub(crate) is_variable: bool,
    target: Target,
}

pub(crate) struct Field<'a> {
    pub(crate) source: &'a ast::Field,
    /// The value, if the field is a constant in the sense of the language.
    pub(crate) constant: Option<ExpressionKind>,
    /// The initial value, if it is a constant expression or `null`.
    initial: Option<ExpressionKind>,
    /// The variable, unless the field is a constant.
    pub(crate) global: Option<GlobalIndex>,
}

pub(crate) struct Class<'a> {
    pub(crate) source: &'a ast::Class,
    pub(crate) is_library: bool,
    pub(crate) fields: Vec<Field<'a>>,
    pub(crate) methods: HashMap<&'a str, Vec<Method<'a>>>,
    /// The function that initializes the fields, if that needs code.
    pub(crate) initializer: Option<FunctionIndex>,
}

/// A library method that is called and therefore has to be compiled.
pub(crate) struct Request<'a> {
    pub(crate) class: ClassIndex,
    pub(crate) method: &'a ast::Method,
}

pub(crate) struct Classes<'a> {
    pub(crate) list: Vec<Class<'a>>,
    program: HashMap<&'a str, ClassIndex>,
    library: HashMap<&'a str, ClassIndex>,
    pub(crate) globals: Vec<hir::Global>,
    /// The function index that the next requested method gets.
    next_function: Cell<usize>,
    pub(crate) requests: RefCell<Vec<Request<'a>>>,
}

impl<'a> Classes<'a> {
    /// Collects all declarations and evaluates constants.
    ///
    /// Functions are numbered in this order: the methods of the program, the
    /// initializers of its classes, and library methods as they are requested.
    pub(crate) fn new(
        program: &'a [ast::Class],
        library: &'a [ast::Class],
    ) -> Result<Self, JavaError> {
        let mut classes = Self {
            list: Vec::new(),
            program: HashMap::new(),
            library: HashMap::new(),
            globals: Vec::new(),
            next_function: Cell::new(0),
            requests: RefCell::new(Vec::new()),
        };
        for source in program {
            let class = classes.class(source, false)?;
            let index = ClassIndex(classes.list.len());
            if classes.program.insert(&source.name, index).is_some() {
                return source
                    .position
                    .semantic(format!("class `{}` is already defined", source.name));
            }
            classes.list.push(class);
        }
        for source in library {
            let class = classes.class(source, true)?;
            let index = ClassIndex(classes.list.len());
            classes.library.insert(&source.name, index);
            classes.list.push(class);
        }
        classes.evaluate_constants();
        classes.allocate_globals();
        Ok(classes)
    }

    fn new_function(&self) -> FunctionIndex {
        let index = self.next_function.get();
        self.next_function.set(index + 1);
        FunctionIndex(index)
    }

    fn class(&self, source: &'a ast::Class, is_library: bool) -> Result<Class<'a>, JavaError> {
        let mut fields: Vec<Field<'a>> = Vec::new();
        for field in &source.fields {
            if fields.iter().any(|other| other.source.name == field.name) {
                return field
                    .position
                    .semantic(format!("field `{}` is already defined", field.name));
            }
            fields.push(Field {
                source: field,
                constant: None,
                initial: None,
                global: None,
            });
        }

        let mut methods: HashMap<&str, Vec<Method<'a>>> = HashMap::new();
        for method in &source.methods {
            let target = if !is_library {
                Target::Function(self.new_function())
            } else if method.body.is_some() {
                Target::Library(Cell::new(None))
            } else {
                match (&*method.name, native(&method.name)) {
                    ("units", _) => Target::Intrinsic(Intrinsic::Units),
                    ("unit", _) => Target::Intrinsic(Intrinsic::Unit),
                    (_, Some(function)) => Target::Runtime(function),
                    _ => return method.position.unsupported("this native method"),
                }
            };
            let parameters: Vec<JavaType> = method
                .parameters
                .iter()
                .map(|parameter| parameter.ty)
                .collect();
            let overloads = methods.entry(&method.name).or_default();
            if overloads.iter().any(|other| other.parameters == parameters) {
                return method.position.semantic(format!(
                    "method `{}` is already defined with the same parameter types",
                    method.name
                ));
            }
            overloads.push(Method {
                source: method,
                parameters,
                result: method.result,
                is_private: method.is_private,
                is_variable: method
                    .parameters
                    .iter()
                    .any(|parameter| parameter.is_variable),
                target,
            });
        }
        Ok(Class {
            source,
            is_library,
            fields,
            methods,
            initializer: None,
        })
    }

    /// Finds the initial values that are constant expressions. They can refer to
    /// constants declared later or in other classes, so this repeats until it
    /// finds no more.
    fn evaluate_constants(&mut self) {
        loop {
            let mut found = Vec::new();
            for (class, info) in self.list.iter().enumerate() {
                for (index, field) in info.fields.iter().enumerate() {
                    let Some(value) = &field.source.value else {
                        continue;
                    };
                    if field.initial.is_none() && may_be_constant(value) {
                        // Errors are reported when the initializer is compiled.
                        let checker = MethodChecker::new(self, ClassIndex(class));
                        if let Some(value) = checker.constant(value, field.source.ty) {
                            found.push((class, index, value));
                        }
                    }
                }
            }
            if found.is_empty() {
                return;
            }
            for (class, index, value) in found {
                let field = &mut self.list[class].fields[index];
                let is_null = matches!(value, ExpressionKind::Constant(Constant::NullRef(_)));
                if field.source.is_final && !is_null {
                    field.constant = Some(value.clone());
                }
                field.initial = Some(value);
            }
        }
    }

    /// Creates the variables. Initial values take effect without running code up
    /// to the first one that is computed; from there on, order matters.
    fn allocate_globals(&mut self) {
        let mut initializers = Vec::new();
        for (index, class) in self.list.iter_mut().enumerate() {
            let mut needs_code = false;
            for field in &mut class.fields {
                if field.constant.is_some() {
                    continue;
                }
                // Strings are not constants of NIR, so assigning them takes code.
                let initial = match field.initial {
                    Some(ExpressionKind::Constant(value)) => Some(value),
                    _ => None,
                };
                needs_code |= field.source.value.is_some() && initial.is_none();
                let initial = initial.filter(|_| !needs_code);
                field.global = Some(GlobalIndex(self.globals.len()));
                self.globals.push(hir::Global {
                    name: format!("{}.{}", class.source.name, field.source.name),
                    initial: initial.unwrap_or_else(|| field.source.ty.zero()),
                });
            }
            if needs_code {
                initializers.push(index);
            }
        }
        for index in initializers {
            self.list[index].initializer = Some(self.new_function());
        }
    }

    /// Finds a class by the name that code in class `from` uses.
    pub(crate) fn find(&self, name: &str, from: ClassIndex) -> Option<ClassIndex> {
        if self.list[from.0].is_library {
            return self.in_library(name);
        }
        let own = self.program.get(name).copied();
        // Names with a dollar sign are internal to the library.
        own.or_else(|| self.in_library(name).filter(|_| !name.starts_with('$')))
    }

    /// Finds a class of the library.
    pub(crate) fn in_library(&self, name: &str) -> Option<ClassIndex> {
        self.library.get(name).copied()
    }

    /// Whether the program defines a class of this name itself.
    pub(crate) fn is_redefined(&self, name: &str) -> bool {
        self.program.contains_key(name)
    }

    /// Finds out how to call a method, requesting its compilation if necessary.
    pub(crate) fn callee(&self, class: ClassIndex, method: &Method<'a>) -> Callee {
        match &method.target {
            Target::Function(index) => Callee::Function(*index),
            Target::Runtime(function) => Callee::Runtime(function),
            Target::Intrinsic(intrinsic) => Callee::Intrinsic(*intrinsic),
            Target::Library(index) => Callee::Function(index.get().unwrap_or_else(|| {
                let new = self.new_function();
                index.set(Some(new));
                self.requests.borrow_mut().push(Request {
                    class,
                    method: method.source,
                });
                new
            })),
        }
    }
}

/// What a call refers to in HIR.
pub(crate) enum Callee {
    Function(FunctionIndex),
    Runtime(&'static RuntimeFunction),
    Intrinsic(Intrinsic),
}

/// Finds the runtime function behind a native library method.
fn native(name: &str) -> Option<&'static RuntimeFunction> {
    runtime::find(&format!("neon_math_{name}"))
        .or_else(|| runtime::find(&format!("neon_java_{name}")))
}

/// Whether an expression consists only of what constant expressions may contain.
fn may_be_constant(expression: &ast::Expression) -> bool {
    match &expression.kind {
        ast::ExpressionKind::Literal(_) | ast::ExpressionKind::Name(_) => true,
        ast::ExpressionKind::Unary(_, operand) | ast::ExpressionKind::Cast(_, operand) => {
            may_be_constant(operand)
        }
        ast::ExpressionKind::Binary(_, lhs, rhs) => may_be_constant(lhs) && may_be_constant(rhs),
        ast::ExpressionKind::Conditional(condition, then_value, else_value) => {
            [condition, then_value, else_value]
                .into_iter()
                .all(|operand| may_be_constant(operand))
        }
        ast::ExpressionKind::Call { .. }
        | ast::ExpressionKind::MethodCall { .. }
        | ast::ExpressionKind::Member(..)
        | ast::ExpressionKind::Index(..)
        | ast::ExpressionKind::NewArray(..)
        | ast::ExpressionKind::Elements(..)
        | ast::ExpressionKind::Assign { .. }
        | ast::ExpressionKind::Step { .. }
        | ast::ExpressionKind::Switch(_) => false,
    }
}
