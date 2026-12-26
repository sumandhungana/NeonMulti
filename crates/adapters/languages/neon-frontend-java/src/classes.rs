//! The classes of a program and of the library, with their fields and methods.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir::ExpressionKind;
use neon_hir::{self as hir, FunctionIndex, GlobalIndex};
use neon_nir::{Constant, FieldIndex, HeapType};

use crate::ast;
use crate::check::MethodChecker;
use crate::error::{JavaError, Position};
use crate::types::{self, ClassType, JavaType};

/// The position of a class in [`Classes::list`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClassIndex(pub(crate) usize);

/// How a method is called.
enum Target {
    /// A function that is compiled once something requests it.
    Function(Cell<Option<FunctionIndex>>),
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

/// The code that a function is compiled from.
#[derive(Clone, Copy)]
pub(crate) enum Code<'a> {
    Method(&'a ast::Method),
    /// `None` for the constructor of a class that declares none.
    Constructor(Option<&'a ast::Constructor>),
    /// The initial values of static fields.
    Initializer,
}

/// A method or constructor.
pub(crate) struct Method<'a> {
    pub(crate) name: &'a str,
    pub(crate) parameters: Vec<JavaType>,
    pub(crate) result: Option<JavaType>,
    pub(crate) is_private: bool,
    pub(crate) is_static: bool,
    /// Whether the last parameter takes any number of arguments.
    pub(crate) is_variable: bool,
    code: Code<'a>,
    target: Target,
}

pub(crate) struct Field<'a> {
    pub(crate) source: &'a ast::Field,
    pub(crate) ty: JavaType,
    /// The value, if the field is a constant in the sense of the language.
    pub(crate) constant: Option<ExpressionKind>,
    /// The initial value, if it is a constant expression or `null`.
    initial: Option<ExpressionKind>,
    /// The variable of a static field, unless it is a constant.
    pub(crate) global: Option<GlobalIndex>,
    /// The position in the object of an instance field.
    pub(crate) member: Option<FieldIndex>,
}

pub(crate) struct Class<'a> {
    pub(crate) source: &'a ast::Class,
    /// The name, including those of the classes around it.
    pub(crate) name: String,
    pub(crate) outer: Option<ClassIndex>,
    pub(crate) is_library: bool,
    pub(crate) fields: Vec<Field<'a>>,
    pub(crate) methods: Vec<Method<'a>>,
    pub(crate) constructors: Vec<Method<'a>>,
    /// The function that initializes the static fields, if that needs code, and the
    /// variable that keeps it from running twice.
    pub(crate) initializer: Option<(FunctionIndex, GlobalIndex)>,
}

pub(crate) struct Classes<'a> {
    pub(crate) list: Vec<Class<'a>>,
    program: HashMap<&'a str, ClassIndex>,
    library: HashMap<&'a str, ClassIndex>,
    pub(crate) globals: Vec<hir::Global>,
    /// What to compile, in the order of the functions' indices.
    pub(crate) functions: RefCell<Vec<(ClassIndex, Code<'a>)>>,
}

impl<'a> Classes<'a> {
    /// Collects all declarations and evaluates constants. Requests everything in the
    /// program; library methods are requested when they are called.
    pub(crate) fn new(
        program: &'a [ast::Class],
        library: &'a [ast::Class],
    ) -> Result<Self, JavaError> {
        let mut classes = Self {
            list: Vec::new(),
            program: HashMap::new(),
            library: HashMap::new(),
            globals: Vec::new(),
            functions: RefCell::new(Vec::new()),
        };
        for (sources, is_library) in [(program, false), (library, true)] {
            for source in sources {
                let index = ClassIndex(classes.list.len());
                let names = if is_library {
                    &mut classes.library
                } else {
                    &mut classes.program
                };
                if names.insert(&source.name, index).is_some() {
                    return source
                        .position
                        .semantic(format!("class `{}` is already defined", source.name));
                }
                classes.add(source, None, is_library)?;
            }
        }
        // Members can refer to any class.
        for index in 0..classes.list.len() {
            classes.add_members(ClassIndex(index))?;
        }
        classes.evaluate_constants();
        classes.request_program();
        classes.allocate_globals();
        Ok(classes)
    }

    /// Adds a class and those nested in it, without their members.
    fn add(
        &mut self,
        source: &'a ast::Class,
        outer: Option<ClassIndex>,
        is_library: bool,
    ) -> Result<(), JavaError> {
        let mut name = source.name.clone();
        let mut surrounding = outer;
        while let Some(index) = surrounding {
            let class = &self.list[index.0];
            if class.source.name == source.name {
                return source.position.semantic(format!(
                    "class `{}` has the name of a class around it",
                    source.name
                ));
            }
            surrounding = class.outer;
        }
        if let Some(outer) = outer {
            name = format!("{}.{name}", self.list[outer.0].name);
        }
        let index = ClassIndex(self.list.len());
        self.list.push(Class {
            source,
            name,
            outer,
            is_library,
            fields: Vec::new(),
            methods: Vec::new(),
            constructors: Vec::new(),
            initializer: None,
        });
        for (position, nested) in source.nested.iter().enumerate() {
            if source.nested[..position]
                .iter()
                .any(|other| other.name == nested.name)
            {
                return nested
                    .position
                    .semantic(format!("class `{}` is already defined", nested.name));
            }
            self.add(nested, Some(index), is_library)?;
        }
        Ok(())
    }

    fn add_members(&mut self, index: ClassIndex) -> Result<(), JavaError> {
        let source = self.list[index.0].source;
        let is_library = self.list[index.0].is_library;
        let mut fields: Vec<Field<'a>> = Vec::new();
        let mut members = 0;
        for field in &source.fields {
            if fields.iter().any(|other| other.source.name == field.name) {
                return field
                    .position
                    .semantic(format!("field `{}` is already defined", field.name));
            }
            if field.is_static && field.is_final && field.value.is_none() {
                return field
                    .position
                    .unsupported("final static fields without an initial value");
            }
            let member = (!field.is_static).then(|| FieldIndex::from_raw(members));
            members += u32::from(member.is_some());
            fields.push(Field {
                source: field,
                ty: self.resolve(&field.ty, index)?,
                constant: None,
                initial: None,
                global: None,
                member,
            });
        }

        let mut methods: Vec<Method<'a>> = Vec::new();
        for method in &source.methods {
            let target = if method.body.is_some() {
                Target::Function(Cell::new(None))
            } else {
                match (&*method.name, native(&method.name)) {
                    ("units", _) => Target::Intrinsic(Intrinsic::Units),
                    ("unit", _) => Target::Intrinsic(Intrinsic::Unit),
                    (_, Some(function)) => Target::Runtime(function),
                    _ => return method.position.unsupported("this native method"),
                }
            };
            let result = match &method.result {
                Some(result) => Some(self.resolve(result, index)?),
                None => None,
            };
            // Every class inherits these from `Object`, which restricts them.
            let inherited = match &*method.name {
                "toString" => Some(JavaType::String),
                "hashCode" => Some(JavaType::Int),
                _ => None,
            };
            if !is_library
                && method.parameters.is_empty()
                && inherited.is_some()
                && (!method.is_public || method.is_static || result != inherited)
            {
                return method.position.semantic(format!(
                    "`{}` must be public, not static, and have the result type of the \
                     method in `Object`",
                    method.name
                ));
            }
            methods.push(Method {
                name: &method.name,
                parameters: self.resolve_parameters(&method.parameters, index)?,
                result,
                is_private: method.is_private,
                is_static: method.is_static,
                is_variable: method
                    .parameters
                    .iter()
                    .any(|parameter| parameter.is_variable),
                code: Code::Method(method),
                target,
            });
            require_new(&methods, method.position)?;
        }

        let mut constructors: Vec<Method<'a>> = Vec::new();
        for constructor in &source.constructors {
            constructors.push(Method {
                name: &source.name,
                parameters: self.resolve_parameters(&constructor.parameters, index)?,
                result: None,
                is_private: constructor.is_private,
                is_static: false,
                is_variable: constructor
                    .parameters
                    .iter()
                    .any(|parameter| parameter.is_variable),
                code: Code::Constructor(Some(constructor)),
                target: Target::Function(Cell::new(None)),
            });
            require_new(&constructors, constructor.position)?;
        }
        if constructors.is_empty() {
            constructors.push(Method {
                name: &source.name,
                parameters: Vec::new(),
                result: None,
                is_private: false,
                is_static: false,
                is_variable: false,
                code: Code::Constructor(None),
                target: Target::Function(Cell::new(None)),
            });
        }
        let class = &mut self.list[index.0];
        class.fields = fields;
        class.methods = methods;
        class.constructors = constructors;
        Ok(())
    }

    fn resolve_parameters(
        &self,
        parameters: &[ast::Parameter],
        from: ClassIndex,
    ) -> Result<Vec<JavaType>, JavaError> {
        parameters
            .iter()
            .map(|parameter| self.resolve(&parameter.ty, from))
            .collect()
    }

    /// Finds the type that a name in class `from` refers to.
    pub(crate) fn resolve(
        &self,
        name: &ast::TypeName,
        from: ClassIndex,
    ) -> Result<JavaType, JavaError> {
        let mut ty = match &name.base {
            ast::BaseType::Basic(ty) => *ty,
            ast::BaseType::Class(path) => match self.find_path(path, from) {
                Some((class, count)) if count == path.len() => self.class_type(class),
                _ => {
                    return name
                        .position
                        .unsupported(format!("the class `{}`", path.join(".")));
                }
            },
        };
        for _ in 0..name.dimensions {
            ty = match ty.array() {
                Some(array) => array,
                None => {
                    return name
                        .position
                        .unsupported("arrays with this many dimensions");
                }
            };
        }
        Ok(ty)
    }

    pub(crate) fn class_type(&self, class: ClassIndex) -> JavaType {
        let index = u32::try_from(class.0).unwrap_or(u32::MAX);
        JavaType::Class(ClassType::new(index, &self.list[class.0].name))
    }

    /// Describes the objects of all classes.
    pub(crate) fn heap_types(&self) -> Vec<HeapType> {
        types::heap_types(self.list.iter().enumerate().filter_map(|(index, class)| {
            let JavaType::Class(ty) = self.class_type(ClassIndex(index)) else {
                return None;
            };
            let members = class.fields.iter().filter(|field| field.member.is_some());
            let members = members.map(|field| neon_nir::Field {
                name: field.source.name.clone(),
                ty: field.ty.nir(),
            });
            Some((ty, members.collect()))
        }))
    }

    /// Requests all methods and constructors of the program, so that all of them are
    /// checked. Constructors that nobody wrote have nothing to check on their own.
    fn request_program(&self) {
        for (index, class) in self.list.iter().enumerate() {
            if class.is_library {
                continue;
            }
            let has_values = class
                .fields
                .iter()
                .any(|field| field.member.is_some() && field.source.value.is_some());
            let constructors = class.constructors.iter().filter(|constructor| {
                has_values || matches!(constructor.code, Code::Constructor(Some(_)))
            });
            for method in class.methods.iter().chain(constructors) {
                self.callee(ClassIndex(index), method);
            }
        }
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
                        if let Some(value) = checker.constant(value, field.ty) {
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
                if field.constant.is_some() || field.member.is_some() {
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
                    name: format!("{}.{}", class.name, field.source.name),
                    initial: initial.unwrap_or_else(|| field.ty.zero()),
                });
            }
            if needs_code {
                initializers.push(index);
            }
        }
        for index in initializers {
            let started = GlobalIndex(self.globals.len());
            self.globals.push(hir::Global {
                name: format!("{}.<clinit> started", self.list[index].name),
                initial: Constant::Bool(false),
            });
            let function = self.request(ClassIndex(index), Code::Initializer);
            self.list[index].initializer = Some((function, started));
        }
    }

    fn request(&self, class: ClassIndex, code: Code<'a>) -> FunctionIndex {
        let mut functions = self.functions.borrow_mut();
        functions.push((class, code));
        FunctionIndex(functions.len() - 1)
    }

    /// Finds a class by the name that code in class `from` uses.
    pub(crate) fn find(&self, name: &str, from: ClassIndex) -> Option<ClassIndex> {
        let mut surrounding = Some(from);
        while let Some(index) = surrounding {
            let class = &self.list[index.0];
            if class.source.name == name {
                return Some(index);
            }
            if let Some(nested) = self.find_nested(index, name) {
                return Some(nested);
            }
            surrounding = class.outer;
        }
        if self.list[from.0].is_library {
            return self.in_library(name);
        }
        let own = self.program.get(name).copied();
        // Names with a dollar sign are internal to the library.
        own.or_else(|| self.in_library(name).filter(|_| !name.starts_with('$')))
    }

    fn find_nested(&self, outer: ClassIndex, name: &str) -> Option<ClassIndex> {
        let is_match = |class: &Class<'_>| class.outer == Some(outer) && class.source.name == name;
        self.list.iter().position(is_match).map(ClassIndex)
    }

    /// Finds the class that names separated by dots begin with, and how many of the
    /// names belong to it. Fields take precedence over nested classes.
    pub(crate) fn find_path(
        &self,
        path: &[String],
        from: ClassIndex,
    ) -> Option<(ClassIndex, usize)> {
        let mut class = self.find(path.first()?, from)?;
        let mut count = 1;
        while let Some(name) = path.get(count) {
            let fields = &self.list[class.0].fields;
            if fields.iter().any(|field| field.source.name == *name) {
                break;
            }
            let Some(nested) = self.find_nested(class, name) else {
                break;
            };
            class = nested;
            count += 1;
        }
        Some((class, count))
    }

    /// The class around a class that is not nested itself. All code within it can use
    /// private members.
    pub(crate) fn outermost(&self, mut class: ClassIndex) -> ClassIndex {
        while let Some(outer) = self.list[class.0].outer {
            class = outer;
        }
        class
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
            Target::Runtime(function) => Callee::Runtime(function),
            Target::Intrinsic(intrinsic) => Callee::Intrinsic(*intrinsic),
            Target::Function(index) => Callee::Function(index.get().unwrap_or_else(|| {
                let new = self.request(class, method.code);
                index.set(Some(new));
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

/// Checks that the last of several methods differs from the others.
fn require_new(methods: &[Method<'_>], position: Position) -> Result<(), JavaError> {
    let Some((last, others)) = methods.split_last() else {
        return Ok(());
    };
    let is_same =
        |other: &Method<'_>| other.name == last.name && other.parameters == last.parameters;
    if others.iter().any(is_same) {
        return position.semantic(format!(
            "method `{}` is already defined with the same parameter types",
            last.name
        ));
    }
    Ok(())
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
        | ast::ExpressionKind::This
        | ast::ExpressionKind::New(..)
        | ast::ExpressionKind::NewArray(..)
        | ast::ExpressionKind::Elements(..)
        | ast::ExpressionKind::Assign { .. }
        | ast::ExpressionKind::Step { .. }
        | ast::ExpressionKind::Switch(_) => false,
    }
}
