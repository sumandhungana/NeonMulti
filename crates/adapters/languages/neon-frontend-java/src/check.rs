//! Checks the rules of the language and produces HIR.
//!
//! Besides types, this covers the rules on reachability and on variables being
//! assigned before use. The latter is slightly stricter than Java in that
//! assignments within `&&`, `||` and `?:` count only if they always happen.

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{FunctionIndex, GlobalIndex, LocalId, LoopId};
use neon_nir::{Constant, FieldIndex, IntPredicate, SourceFileId, SourceLocation, Type};

use crate::ast::{
    self, BinaryOp, Expression, ExpressionKind, Literal, Method, StatementKind, UnaryOp,
};
use crate::calls::Given;
use crate::classes::{Class, ClassIndex, Classes, Code, Initializer, OBJECT_CLASS};
use crate::error::{JavaError, LIBRARY_FILE, Position};
use crate::exceptions::Thrown;
use crate::files::LIBRARY_PATH;
use crate::fold::{fold, integer_value};
use crate::generics::{Context, is_within_bounds, pair, parameters};
use crate::lambdas::{Surrounding, needs_target};
use crate::lexer;
use crate::parser::{self, Origin};
use crate::statements::{Expected, JumpTarget, State, merge};
use crate::types::{ClassType, JavaType, LONG, intern_types};
use crate::values::{
    add_pieces, array_get, array_set, as_type, compare, conditional_type, constant, convert,
    expression, runtime_statement, sequence, string, type_index, unary,
};
pub(crate) type Result<T> = std::result::Result<T, JavaError>;

/// From this length on, an array is only created if there is memory for it.
const LARGE_LENGTH: i32 = 1 << 20;

/// The part of the Java library that NeonMulti provides.
const LIBRARY: &str = concat!(
    include_str!("../library/lang.java"),
    include_str!("../library/thread.java"),
    include_str!("../library/util.java"),
    include_str!("../library/text.java"),
    include_str!("../library/math.java"),
    include_str!("../library/stream.java"),
    include_str!("../library/everyday.java"),
    include_str!("../library/concurrent.java")
);

/// Checks the files of a program, given their paths. It starts in the first one. Also returns
/// descriptions of what is not supported in the libraries that it uses.
pub(crate) fn check(
    paths: &[String],
    program: &[ast::File],
) -> Result<(hir::Program, Vec<String>)> {
    // Parsed once, however many programs are compiled.
    static PARSED: LazyLock<Result<ast::File>> =
        LazyLock::new(|| parser::parse(lexer::tokenize(LIBRARY, LIBRARY_FILE)?, Origin::Library));
    let library = PARSED.as_ref().map_err(Clone::clone)?;
    let mut classes = Classes::new(program, library)?;
    classes.paths = paths.to_vec();
    // Stack traces name the files that compiled classes came from.
    let traced = |(path, file): (&String, &ast::File)| match &file.trace_name {
        Some(name) => Path::new(path)
            .with_file_name(name)
            .to_string_lossy()
            .into_owned(),
        None => path.clone(),
    };
    let paths: Vec<String> = paths.iter().zip(program).map(traced).collect();

    // Some rules concern fields that no code may use.
    for index in (0..classes.list.len()).map(ClassIndex) {
        if classes.is_dependency(index) {
            continue;
        }
        check_final_fields(&classes.list[index.0])?;
        if classes.list[index.0].initializer.is_none() {
            MethodChecker::new(&classes, index).static_values()?;
        }
    }
    let first = program.first().and_then(|file| file.classes.first());
    let name = first.map_or("empty", |class| &class.name);
    let program = assemble(&classes, name, &paths)?;
    Ok((program, classes.unsupported.take()))
}

/// Compiles all functions that are requested, and describes the program.
fn assemble(classes: &Classes<'_>, name: &str, paths: &[String]) -> Result<hir::Program> {
    let Compiled {
        mut functions,
        start: start_function,
        has_library_code,
        threads,
    } = compile_all(classes, paths).map_err(|error| classes.needed(error))?;

    let mut source_files = paths.to_vec();
    if has_library_code {
        source_files.push(LIBRARY_PATH.to_owned());
    }
    let mut entry = Vec::new();
    for function in start_function
        .into_iter()
        .flat_map(|start| [prepare(), start])
    {
        entry.push(FunctionIndex(functions.len()));
        functions.push(function);
    }
    let [frames, depth] = call_stack(classes);
    Ok(hir::Program {
        name: name.to_owned(),
        source_files,
        heap_types: classes.heap_types(),
        globals: classes.globals.clone(),
        functions,
        entry,
        exception_type: Some(classes.throwable().heap_type()),
        call_stack: Some(hir::CallStack { frames, depth }),
        threads,
    })
}

struct Compiled {
    functions: Vec<hir::Function>,
    /// The function that starts the program.
    start: Option<hir::Function>,
    has_library_code: bool,
    threads: Option<hir::Threads>,
}

/// Compiles everything that is requested.
fn compile_all(classes: &Classes<'_>, paths: &[String]) -> Result<Compiled> {
    let mut functions: Vec<Option<hir::Function>> = Vec::new();
    let mut main = None;
    let mut start_function = None;
    let mut threads = None;
    // The code of these depends on all other functions and classes.
    let mut last = Vec::new();
    let mut has_library_code = false;
    let mut hopeless = Vec::new();
    loop {
        // Compiling a function can request others.
        let index = functions.len();
        let request = classes.functions.borrow().get(index).copied();
        if let Some((class, code)) = request {
            classes.start_function(index);
            classes.check_code(class)?;
            let info = &classes.list[class.0];
            has_library_code |= info.is_library;
            let mut checker = MethodChecker::new(classes, class);
            classes.is_hopeless.set(false);
            classes.failure.take();
            // In libraries that the program uses, not everything has to be supported.
            let or_failing = |result: Result<hir::Function>| match result {
                Err(error) if classes.is_tolerant(class) => {
                    let checker = MethodChecker::new(classes, class);
                    checker.failing(code, index, &error).ok_or(error)
                }
                result => result,
            };
            let function = match code {
                // The code around these compiles them.
                Code::Lambda(_) => None,
                Code::Method(_) | Code::Constructor(_) if classes.is_in_method(class) => None,
                Code::Method(method) => {
                    // Only programs that can start a thread have to share their time.
                    if Some(class) == classes.in_library("Thread") && method.name == "start" {
                        threads = Some(thread_functions(classes, class));
                    }
                    let is_program = info.source.position.file == 0 && info.outer.is_none();
                    if is_program && method.is_main() && main.is_none() {
                        main = Some((class, FunctionIndex(index)));
                    }
                    checker.method_name = &method.name;
                    Some(or_failing(checker.method(method))?)
                }
                Code::Constructor(constructor) => {
                    checker.method_name = "new";
                    Some(or_failing(checker.constructor(constructor))?)
                }
                Code::Initializer => {
                    checker.method_name = "static";
                    Some(or_failing(checker.initializer())?)
                }
                Code::Dispatch(..)
                | Code::TypeName
                | Code::CheckStore
                | Code::Describe
                | Code::EnumConstants => {
                    last.push((index, class, code));
                    None
                }
            };
            functions.push(function);
            if classes.is_hopeless.get()
                && let Some(error) = classes.failure.take()
            {
                hopeless.push((index, error));
            }
            continue;
        }
        if let (Some((class, main)), None) = (main, &start_function) {
            start_function = Some(start(classes, class, main, threads.is_some()));
        }
        for &(index, class, code) in &last {
            let checker = MethodChecker::new(classes, class);
            functions[index] = Some(match code {
                Code::Dispatch(class, method) => checker.dispatcher((class, method)),
                Code::CheckStore => checker.store_check(&classes.arrays.borrow()),
                Code::EnumConstants => checker.enum_constants(),
                Code::Describe => checker.describe(&classes.functions.borrow(), paths),
                _ => checker.type_name(&classes.arrays.borrow()),
            });
        }
        // Those can request functions as well, which in turn can affect them.
        if classes.functions.borrow().len() == functions.len() {
            break;
        }
    }
    classes.check_created()?;
    // Code of the program that calls them could not do anything but fail.
    for (index, error) in hopeless {
        if let Some(error) = classes.directly_needed(index, error) {
            return Err(error);
        }
    }

    let mut compiled = Vec::new();
    for (index, function) in functions.into_iter().enumerate() {
        let (class, code) = classes.functions.borrow()[index];
        let function = match (function.or_else(|| classes.take_kept(index)), code) {
            (Some(function), _) => Some(function),
            // Nothing creates objects of this class.
            (None, Code::Method(method)) => {
                match MethodChecker::new(classes, class).method(method) {
                    Err(error) if classes.is_dependency(class) => {
                        MethodChecker::new(classes, class).failing(code, index, &error)
                    }
                    result => Some(result?),
                }
            }
            (None, _) if classes.is_dependency(class) => {
                let error = classes.list[class.0].source.position;
                let error = error.unsupported::<()>("a class in unsupported code").err();
                error.and_then(|error| {
                    MethodChecker::new(classes, class).failing(code, index, &error)
                })
            }
            (None, _) => None,
        };
        let Some(mut function) = function else {
            return classes.list[class.0]
                .source
                .position
                .unsupported("anonymous classes here");
        };
        function.is_traced |= !classes.list[class.0].is_library
            && matches!(
                code,
                Code::Method(_) | Code::Constructor(_) | Code::Initializer
            );
        compiled.push(function);
    }
    Ok(Compiled {
        functions: compiled,
        start: start_function,
        has_library_code,
        threads,
    })
}

/// The functions of the library that each program with threads needs.
fn thread_functions(classes: &Classes<'_>, class: ClassIndex) -> hir::Threads {
    let checker = MethodChecker::new(classes, class);
    let function = |name| match checker.library_call("Thread", name, &[], Vec::new()).kind {
        hir::ExpressionKind::Call(function, _) => function,
        _ => unreachable!("methods with a body are functions"),
    };
    hir::Threads {
        entry: function("$main"),
        pause: function("$pause"),
    }
}

/// The variables of the library that keep track of calls.
fn call_stack(classes: &Classes<'_>) -> [GlobalIndex; 2] {
    ["frames", "depth"].map(|name| {
        let class = classes.in_library("$Trace");
        class
            .and_then(|class| classes.find_field(class, name))
            .and_then(|(class, field)| classes.list[class.0].fields[field].global)
            .expect("the library has the fields that the compiler uses")
    })
}

/// The name of a variable. The parser gives numbers to names that are also those of classes
/// within methods.
pub(crate) fn without_number(name: &str) -> &str {
    name.trim_start_matches(|c: char| c.is_ascii_digit())
}

/// Checks that type arguments are within the bounds of the variables they replace.
pub(crate) fn check_bounds(ty: JavaType, position: Position) -> Result<()> {
    match ty {
        JavaType::Class(class) => {
            let variables = parameters(class.index);
            let map = pair(variables, class.arguments);
            for (&variable, &argument) in variables.iter().zip(class.arguments) {
                if let JavaType::Wildcard(..) = argument {
                    continue;
                }
                if !is_within_bounds(variable, argument, &map) {
                    return position.semantic(format!(
                        "`{argument}` is not within the bounds of the type variable `{variable}`"
                    ));
                }
                check_bounds(argument, position)?;
            }
            Ok(())
        }
        JavaType::Array(..) => match ty.element() {
            Some(element) => check_bounds(element, position),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// Checks that arrays of a type can be created: they have to know the class of their elements.
fn check_array(mut ty: JavaType, position: Position) -> Result<()> {
    while let Some(element) = ty.element() {
        ty = element;
    }
    let is_unknown = match ty {
        JavaType::Variable(_) => true,
        JavaType::Class(class) => class.arguments.iter().any(|&ty| ty != JavaType::any()),
        _ => false,
    };
    if is_unknown {
        return position.semantic(format!("cannot create arrays of the generic type {ty}"));
    }
    Ok(())
}

/// Checks that final fields have a value if there is no constructor to assign it.
fn check_final_fields(class: &Class<'_>) -> Result<()> {
    // The constructors of a record always assign its components.
    if !class.source.constructors.is_empty()
        || class.source.record().is_some()
        || !class.source.instance_blocks.is_empty()
    {
        return Ok(());
    }
    let is_blank =
        |field: &&ast::Field| field.is_final && !field.is_static && field.value.is_none();
    match class.source.fields.iter().find(is_blank) {
        Some(field) => field.position.semantic(format!(
            "final field `{}` might not have been assigned",
            field.name
        )),
        None => Ok(()),
    }
}

/// Calls a function that takes and returns nothing.
pub(crate) fn call_statement(function: FunctionIndex) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: hir::ExpressionKind::Call(function, Vec::new()),
        location: None,
    })
}

/// The function that tells the runtime about the types it creates objects of.
fn prepare() -> hir::Function {
    let characters = JavaType::Char.array().unwrap_or(JavaType::String);
    let arguments = vec![type_index(JavaType::String), type_index(characters)];
    hir::Function {
        name: "<prepare>".to_owned(),
        parameter_count: 0,
        locals: Vec::new(),
        result: None,
        is_traced: false,
        is_uninterrupted: false,
        body: vec![runtime_statement(&runtime::JAVA_START, arguments)],
    }
}

/// How many calls the program can keep track of. The native stack is full long before.
const MAXIMUM_CALLS: i64 = 1 << 18;

/// The function that initializes the class with `main`, passes the program's arguments to
/// it, and reports exceptions that nothing caught.
fn start(
    classes: &Classes<'_>,
    class: ClassIndex,
    main: FunctionIndex,
    has_threads: bool,
) -> hir::Function {
    let mut checker = MethodChecker::new(classes, class);
    let throwable = classes.throwable();
    let exception = checker.new_local("exception", throwable, true);
    let value = expression(throwable.nir(), hir::ExpressionKind::Local(exception));
    let finish = |value| checker.library_call("Thread", "$finish", &[throwable], vec![value]);
    let (report, last) = if has_threads {
        let nothing = constant(throwable.zero());
        (finish(value), Some(finish(nothing)))
    } else {
        let report = checker.library_call("$Throw", "uncaught", &[throwable], vec![value]);
        (report, None)
    };

    let frames = JavaType::Array(LONG, 1);
    let length = Box::new(constant(Constant::I64(MAXIMUM_CALLS)));
    let array = hir::ExpressionKind::NewArray(frames.heap_type(), length);
    let array = Box::new(expression(frames.nir(), array));
    let array = hir::ExpressionKind::AssignGlobal(call_stack(classes)[0], array);
    let initializer = classes.initializer(class).map(call_statement);
    let arguments = hir::Expression {
        ty: JavaType::String.array().map(JavaType::nir),
        kind: hir::ExpressionKind::RuntimeCall(
            &runtime::JAVA_ARGUMENTS,
            vec![type_index(
                JavaType::String.array().unwrap_or(JavaType::String),
            )],
        ),
        location: None,
    };
    let call = hir::Expression {
        ty: None,
        kind: hir::ExpressionKind::Call(main, vec![arguments]),
        location: None,
    };
    hir::Function {
        name: "<start>".to_owned(),
        parameter_count: 0,
        locals: checker.hir_locals,
        result: None,
        is_traced: false,
        is_uninterrupted: false,
        body: vec![
            hir::Statement::Expression(expression(frames.nir(), array)),
            hir::Statement::Try(Box::new(hir::Try {
                body: initializer
                    .into_iter()
                    .chain([hir::Statement::Expression(call)])
                    .collect(),
                exception,
                handler: vec![hir::Statement::Expression(report)],
            })),
        ]
        .into_iter()
        .chain(last.map(hir::Statement::Expression))
        .collect(),
    }
}

pub(crate) struct Local {
    pub(crate) ty: JavaType,
    pub(crate) is_final: bool,
    /// Whether it belongs to an `instanceof` pattern. Then it is only visible where it
    /// is certainly assigned.
    pub(crate) is_pattern: bool,
    /// The value of a final variable that Java treats as a constant.
    pub(crate) constant: Option<hir::ExpressionKind>,
    /// Whether it was assigned when it already had a value.
    pub(crate) is_changed: bool,
    /// Whether a lambda expression or a class within a method has a copy, so that it must not change.
    pub(crate) is_captured: bool,
}

/// Part of a text that `+` joins.
pub(crate) enum Piece {
    Text(Vec<u16>),
    Value(JavaType, hir::Expression),
}

/// The result of `+`, or of any other expression.
pub(crate) enum Joined {
    Value(JavaType, hir::Expression),
    Text(Vec<Piece>),
}

/// What an assignment changes. Operands are held in variables, so that they are
/// evaluated only once.
pub(crate) enum Place {
    Variable {
        variable: Variable,
        /// The name to show if the variable is final.
        final_name: Option<String>,
    },
    /// A field of an object other than `this`, with the type that its class declares.
    Member(hir::Expression, FieldIndex, JavaType),
    /// An array and an index.
    Element(hir::Expression, hir::Expression),
}

/// What a name without a class refers to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Name {
    Local(LocalId),
    /// A variable of the code around a lambda expression or a class within a method, by its position
    /// there.
    Outer(usize),
    /// The object that the code around belongs to.
    This,
    /// A variable whose initial value is being checked.
    BeingDeclared,
}

/// A variable that an expression refers to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Variable {
    Local(LocalId),
    /// A static field, by its class and position.
    Static(ClassIndex, usize),
    /// A field of `this`, by the class that declares it and its position there.
    Member(ClassIndex, usize),
}

/// A final variable that is assigned after its declaration.
pub(crate) struct Blank {
    pub(crate) variable: Variable,
    /// Stands for whether the variable certainly has a value.
    pub(crate) assigned: LocalId,
    /// Stands for whether the variable certainly has no value.
    pub(crate) unassigned: LocalId,
    /// How many loops surround the declaration.
    pub(crate) loop_count: usize,
}

/// What a method is called on.
pub(crate) enum Receiver {
    None,
    This(hir::Expression),
    /// `super`: the object itself, but without considering its class.
    Super(hir::Expression),
    Object(hir::Expression),
    Text(hir::Expression),
}

/// The fields from a position on, either the static ones or those of objects. The two are
/// initialized at different times.
#[derive(Clone, Copy)]
pub(crate) struct Pending {
    pub(crate) first: usize,
    pub(crate) is_static: bool,
}

impl Receiver {
    pub(crate) const fn is_text(&self) -> bool {
        matches!(self, Self::Text(_))
    }
}

pub(crate) struct MethodChecker<'c, 'a> {
    pub(crate) classes: &'c Classes<'a>,
    pub(crate) class: ClassIndex,
    /// The variable that holds the object, if the code belongs to one.
    pub(crate) this: Option<LocalId>,
    /// The same, also where the object cannot be used yet. The objects around it can.
    pub(crate) object: Option<LocalId>,
    pub(crate) is_constructor: bool,
    /// Whether the code belongs to the creation of an object, including the initial
    /// values of its fields.
    pub(crate) is_creating: bool,
    /// Whether the code is a block among the members of the class.
    pub(crate) is_block: bool,
    pub(crate) blanks: Vec<Blank>,
    /// Variables of `instanceof` patterns that still have to be declared in HIR.
    pub(crate) pattern_variables: Vec<LocalId>,
    /// While initializing a field or running a static block, the fields that cannot be
    /// read yet.
    pub(crate) pending: Option<Pending>,
    /// Whether this only looks for constants, so that no code may be requested.
    pub(crate) is_probing: bool,
    pub(crate) result: Option<JavaType>,
    /// The type variables that the code can use.
    pub(crate) variables: Vec<JavaType>,
    /// What is known about the type of the call or object creation that is checked next.
    pub(crate) expected: Context,
    pub(crate) locals: Vec<Local>,
    pub(crate) hir_locals: Vec<hir::Local>,
    /// The visible local names.
    pub(crate) scope: Vec<(&'a str, Name)>,
    pub(crate) state: State,
    pub(crate) targets: Vec<JumpTarget<'a>>,
    pub(crate) target_count: usize,
    /// The checked exceptions that the code so far can throw.
    pub(crate) thrown: Vec<Thrown>,
    /// For each parameter of a `catch` that still has its first value, the checked
    /// exceptions that it can be.
    pub(crate) caught: HashMap<LocalId, Vec<JavaType>>,
    /// The variables that stand for final ones being unassigned, in the order in which those
    /// were assigned.
    pub(crate) assigned_blanks: Vec<LocalId>,
    /// The variable for the result of a `return` that has to run `finally` first.
    pub(crate) return_value: Option<LocalId>,
    /// The connection to the code around a lambda expression or a class within a method.
    pub(crate) surrounding: Surrounding,
    /// The type that callers get, if it is more general than that of the result.
    pub(crate) returned: Option<JavaType>,
    /// The types of the results so far, if that of the result has to be inferred.
    pub(crate) open_results: Option<Vec<JavaType>>,
    /// The name of the method, for stack traces.
    pub(crate) method_name: &'a str,
    /// Whether something in a library was left out because it is not supported.
    pub(crate) has_failed: bool,
    /// Whether there is a `return` that can be reached.
    pub(crate) has_returned: bool,
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    pub(crate) fn new(classes: &'c Classes<'a>, class: ClassIndex) -> Self {
        Self {
            classes,
            class,
            this: None,
            object: None,
            is_constructor: false,
            is_creating: false,
            is_block: false,
            blanks: Vec::new(),
            pattern_variables: Vec::new(),
            pending: None,
            is_probing: false,
            result: None,
            variables: Vec::new(),
            expected: Context::Unknown,
            locals: Vec::new(),
            hir_locals: Vec::new(),
            scope: Vec::new(),
            state: Some(Vec::new()),
            targets: Vec::new(),
            target_count: 0,
            thrown: Vec::new(),
            caught: HashMap::new(),
            assigned_blanks: Vec::new(),
            return_value: None,
            surrounding: Surrounding::default(),
            returned: None,
            open_results: None,
            method_name: "",
            has_failed: false,
            has_returned: false,
        }
    }

    /// Notes whether this function can do anything but report what is not supported.
    fn finish(&self) {
        let is_hopeless = self.has_failed && self.state.is_none() && !self.has_returned;
        self.classes.is_hopeless.set(is_hopeless);
    }

    /// Creates a function of a library that only reports why it cannot be compiled.
    fn failing(mut self, code: Code<'a>, index: usize, error: &JavaError) -> Option<hir::Function> {
        let info = &self.classes.list[self.class.0];
        let method = match code {
            Code::Method(source) => {
                let mut sources = info.source.methods.iter();
                let position = sources.position(|other| std::ptr::eq(other, source))?;
                Some(&info.methods[position])
            }
            Code::Constructor(Some(source)) => {
                let mut sources = info.source.constructors.iter();
                let position = sources.position(|other| std::ptr::eq(other, source))?;
                Some(&info.constructors[position])
            }
            Code::Initializer | Code::Constructor(None) => None,
            _ => return None,
        };
        let is_static = method.map_or(matches!(code, Code::Initializer), |method| method.is_static);
        if !is_static {
            self.declare_this();
        }
        for &ty in method.iter().flat_map(|method| &method.parameters) {
            self.new_local("parameter", ty, true);
        }
        let parameter_count = self.hir_locals.len();
        let body = self.unsupported(error);
        self.finish();
        let name = method.map_or("<clinit>", |method| method.name);
        Some(hir::Function {
            name: format!("{}.{name} (unsupported {index})", info.name),
            parameter_count,
            locals: self.hir_locals,
            result: method.and_then(|method| method.result).map(JavaType::nir),
            is_traced: false,
            is_uninterrupted: false,
            body,
        })
    }

    pub(crate) fn location(&self, position: Position) -> Option<SourceLocation> {
        // The library comes after the files of the program.
        let class = &self.classes.list[self.class.0];
        let file = if class.is_library {
            self.classes.packages.file_count()
        } else {
            class.source.position.file
        };
        Some(SourceLocation {
            file: SourceFileId::from_raw(file),
            line: position.line,
            column: position.column,
        })
    }

    /// Evaluates the initial value of a field, if it is a constant expression.
    /// Includes `null`, which is not a constant expression but can be treated alike.
    pub(crate) fn constant(
        mut self,
        value: &'a Expression,
        ty: JavaType,
    ) -> Option<hir::ExpressionKind> {
        self.is_probing = true;
        let value = self.assigned_expression(value, ty).ok()?.kind;
        let is_constant = matches!(
            value,
            hir::ExpressionKind::Constant(_) | hir::ExpressionKind::DataArray(..)
        );
        is_constant.then_some(value)
    }

    /// Checks the initial values of static fields and the static blocks. Returns statements
    /// that assign the values, except those of constants, and run the blocks.
    pub(crate) fn static_values(&mut self) -> Result<Vec<hir::Statement>> {
        let classes = self.classes;
        let class = &classes.list[self.class.0];
        for (index, field) in class.fields.iter().enumerate() {
            if field.source.is_static && field.source.is_final && field.source.value.is_none() {
                let assigned = self.new_local(&field.source.name, JavaType::Boolean, false);
                self.declare_blank(Variable::Static(self.class, index), assigned);
            }
        }
        let mut body = Vec::new();
        let mut blocks = class.source.static_blocks.iter().peekable();
        for (index, field) in class.fields.iter().enumerate() {
            while let Some(block) = blocks.next_if(|block| block.field_count <= index) {
                body.push(self.static_block(block)?);
            }
            let Some(value) = field
                .source
                .value
                .as_ref()
                .filter(|_| field.member.is_none())
            else {
                continue;
            };
            self.pending = Some(Pending {
                first: index,
                is_static: true,
            });
            let value = self.assigned_expression(value, field.ty);
            let value = value.map_err(|error| field.problem.clone().unwrap_or(error));
            let value = match value {
                Err(error) if classes.is_dependency(self.class) => {
                    self.pending = None;
                    body.extend(self.unsupported(&error));
                    return Ok(body);
                }
                value => value?,
            };
            if let Some(global) = field.global {
                let kind = hir::ExpressionKind::AssignGlobal(global, Box::new(value));
                body.push(hir::Statement::Expression(expression(field.ty.nir(), kind)));
            }
        }
        for block in blocks {
            body.push(self.static_block(block)?);
        }
        self.pending = None;
        self.check_blank_fields(class.source.position)?;
        self.check_thrown(&[])?;
        self.declare_pattern_variables(&mut body);
        Ok(body)
    }

    fn static_block(&mut self, block: &'a ast::Block) -> Result<hir::Statement> {
        self.member_block(block, true)
    }

    /// Checks a block that initializes the class or an object.
    fn member_block(&mut self, block: &'a ast::Block, is_static: bool) -> Result<hir::Statement> {
        self.pending = Some(Pending {
            first: block.field_count,
            is_static,
        });
        self.is_block = true;
        let body = self.block(&block.body)?;
        self.is_block = false;
        if self.state.is_none() && !self.has_failed {
            return block
                .position
                .semantic("an initializer block must be able to reach its end");
        }
        Ok(hir::Statement::Block(body))
    }

    /// Creates the function that initializes the class when it is first used.
    pub(crate) fn initializer(mut self) -> Result<hir::Function> {
        let mut body = self.static_values()?;
        self.finish();
        let class = &self.classes.list[self.class.0];
        let superclass = class
            .superclass
            .and_then(|class| self.classes.initializer(class));
        if let Some(superclass) = superclass {
            body.insert(0, call_statement(superclass));
        }
        if let Some(Initializer { started, unusual }) = class.initializer {
            let set = |global, value| {
                let value = Box::new(constant(Constant::Bool(value)));
                let kind = hir::ExpressionKind::AssignGlobal(global, value);
                hir::Statement::Expression(expression(Type::Bool, kind))
            };
            let number = i32::try_from(self.class.0).unwrap_or(i32::MAX);
            let number = constant(Constant::I32(number));
            let end = |has_failed| {
                let arguments = vec![number.clone(), constant(Constant::I32(has_failed))];
                runtime_statement(&runtime::CLASS_END, arguments)
            };
            let throwable = self.classes.throwable();
            let exception = self.new_local("exception", throwable, true);
            let value = expression(throwable.nir(), hir::ExpressionKind::Local(exception));
            let error = self.library_call("$Throw", "initialization", &[throwable], vec![value]);
            body = vec![
                // Set first, so that code called from here can use the class.
                set(started, true),
                set(unusual, true),
                runtime_statement(&runtime::CLASS_BEGIN, vec![number.clone()]),
                hir::Statement::Try(Box::new(hir::Try {
                    body,
                    exception,
                    handler: vec![end(1), hir::Statement::Throw(error)],
                })),
                set(unusual, false),
                end(0),
            ];
            let name = self.classes.runtime_name(self.class);
            let name = string(&name.encode_utf16().collect::<Vec<_>>());
            let types = [JavaType::Int, JavaType::String];
            let not_ready = self.library_call("$Throw", "notReady", &types, vec![number, name]);
            body = vec![hir::Statement::If {
                condition: expression(Type::Bool, hir::ExpressionKind::Global(started)),
                then_body: vec![hir::Statement::If {
                    condition: expression(Type::Bool, hir::ExpressionKind::Global(unusual)),
                    then_body: vec![hir::Statement::Expression(not_ready)],
                    else_body: Vec::new(),
                }],
                else_body: body,
            }];
        }
        Ok(hir::Function {
            name: format!("{}.<clinit>()", class.name),
            parameter_count: 0,
            locals: self.hir_locals,
            result: None,
            is_traced: false,
            is_uninterrupted: false,
            body,
        })
    }

    /// Declares `this` for code that belongs to an object.
    pub(crate) fn declare_this(&mut self) -> hir::Expression {
        let ty = self.classes.class_type(self.class);
        let this = self.new_local("this", ty, true);
        self.assign(this);
        self.this = Some(this);
        self.object = Some(this);
        expression(ty.nir(), hir::ExpressionKind::Local(this))
    }

    /// Declares parameters and returns their types as text.
    pub(crate) fn declare_parameters(
        &mut self,
        parameters: &'a [ast::Parameter],
    ) -> Result<String> {
        let mut types = Vec::new();
        for parameter in parameters {
            let ty = self.resolve(&parameter.ty)?;
            let local =
                self.declare(&parameter.name, parameter.position, ty, parameter.is_final)?;
            self.assign(local);
            types.push(ty.to_string());
        }
        Ok(types.join(", "))
    }

    /// Checks `Name.class`, or without a name what stands for the class of this code.
    pub(crate) fn class_literal(
        &self,
        name: Option<&ast::TypeName>,
    ) -> Result<(JavaType, hir::Expression)> {
        let ty = match name {
            Some(name) => {
                let ty = self.resolve(name)?;
                if matches!(ty, JavaType::Variable(_)) {
                    return name
                        .position
                        .semantic(format!("the type variable `{ty}` has no class"));
                }
                ty
            }
            None => self.classes.raw_type(self.class),
        };
        let is_interface = matches!(ty, JavaType::Class(class)
            if self.classes.list[class.index as usize].source.is_interface);
        if let Some(class) = self.classes.enumeration(ty) {
            self.classes.note_enum(class);
        }
        let name = self.classes.name_of(ty);
        let arguments = vec![
            string(&name.encode_utf16().collect::<Vec<_>>()),
            constant(Constant::Bool(is_interface)),
        ];
        let types = [JavaType::String, JavaType::Boolean];
        let value = self.library_call("Class", "$of", &types, arguments);
        let result = self.class_of(ty.boxed().unwrap_or(ty));
        Ok((result, value))
    }

    /// The type `Class` with a type argument.
    pub(crate) fn class_of(&self, argument: JavaType) -> JavaType {
        let class = self.classes.in_library("Class");
        match class.map(|class| self.classes.raw_type(class)) {
            Some(JavaType::Class(class)) => JavaType::Class(ClassType {
                arguments: intern_types(&[argument]),
                ..class
            }),
            _ => JavaType::Null,
        }
    }

    pub(crate) fn resolve(&self, name: &ast::TypeName) -> Result<JavaType> {
        let ty = self.classes.resolve(name, self.class, &self.variables)?;
        check_bounds(ty, name.position)?;
        Ok(ty)
    }

    /// Creates the function that initializes an object, which it takes as its first
    /// parameter.
    pub(crate) fn constructor(
        mut self,
        source: Option<&'a ast::Constructor>,
    ) -> Result<hir::Function> {
        let class = &self.classes.list[self.class.0];
        self.is_creating = true;
        self.variables = self.classes.visible_variables(self.class, false, &[]);
        let this = self.declare_this();
        let mut types = String::new();
        if let Some(source) = source {
            types = self.declare_parameters(&source.parameters)?;
        }
        let parameter_count = self.locals.len();
        if let Some(problem) = source.and_then(|source| source.problem.as_ref()) {
            return Err(problem.clone());
        }
        // Bytecode says everything itself, also how fields get their first values.
        if let Some(source) = source
            && let [
                ast::Statement {
                    kind: StatementKind::Compiled(_),
                    ..
                },
            ] = &source.body[..]
        {
            let body = self.block(&source.body)?;
            self.finish();
            return Ok(hir::Function {
                name: format!("{}.<init>({types})", class.name),
                parameter_count,
                locals: self.hir_locals,
                result: None,
                is_traced: false,
                is_uninterrupted: false,
                body,
            });
        }

        let position = source.map_or(class.source.position, |source| source.position);
        let mut statements = source.map_or(&[][..], |source| &source.body);
        let mut body = Vec::new();
        let mut call = None;
        if let [first, rest @ ..] = statements
            && let StatementKind::ConstructorCall {
                is_super,
                arguments,
            } = &first.kind
        {
            statements = rest;
            call = Some((first.position, *is_super, &arguments[..]));
        }
        let is_delegated = matches!(call, Some((_, false, _)));
        if let Some((position, true, _)) = call
            && class.source.is_enum()
        {
            return position.semantic("the constructors of an enum cannot call `super(...)`");
        }
        if class.source.record().is_some() {
            // The components are the fields of the object.
            let components = class.fields.iter().filter(|field| field.member.is_some());
            let parameters = self.locals[1..parameter_count].iter().map(|local| local.ty);
            let is_canonical = components.map(|field| field.ty).eq(parameters);
            if is_canonical && call.is_some() {
                return position
                    .semantic("the constructor for all components cannot call another one");
            }
            if !is_canonical && !is_delegated {
                return position
                    .semantic("other constructors of a record must begin with `this(...)`");
            }
        }
        // Without a call, the constructor of the superclass takes no arguments.
        let (position, _, arguments) = call.unwrap_or((position, true, &[]));
        let target = if is_delegated {
            Some(self.class)
        } else {
            // Enums call their own constructor before that of a constant's body.
            class
                .superclass
                .filter(|_| !class.source.is_constant_body() && !class.source.is_anonymous())
        };
        if target == Some(OBJECT_CLASS) && !arguments.is_empty() {
            return position.semantic("the constructor of `Object` takes no arguments");
        }
        if target.is_some() {
            // The object cannot be used yet.
            let object = self.this.take();
            let from = self.classes.class_type(self.class);
            let to = if is_delegated {
                from
            } else {
                class.supertypes.first().copied().unwrap_or(from)
            };
            let value = convert(this.clone(), from, to);
            let given = (Given::Sources(arguments), true);
            let call = self.construct(position, to, value, given, None);
            self.this = object;
            match call {
                Err(error) if self.classes.is_dependency(self.class) => {
                    self.pattern_variables.clear();
                    body.extend(self.unsupported(&error));
                }
                call => body.extend(call?.1.into_iter().map(hir::Statement::Expression)),
            }
            self.declare_pattern_variables(&mut body);
        }
        if !is_delegated && self.state.is_some() {
            self.declare_blank_fields();
            body.extend(self.field_values(&this)?);
        }
        self.is_constructor = true;
        if self.state.is_some() {
            body.extend(self.block(statements)?);
        }
        if self.state.is_some() {
            let position = source.map_or(class.source.position, |source| source.position);
            self.check_blank_fields(position)?;
        }
        let throws = source.map_or(&[][..], |source| &source.throws);
        self.check_thrown(&self.classes.resolve_exceptions(
            throws,
            self.class,
            &self.variables,
        )?)?;
        let captured = self.load_captured();
        body.splice(0..0, captured);
        self.finish();
        Ok(hir::Function {
            name: format!("{}.<init>({types})", class.name),
            parameter_count,
            locals: self.hir_locals,
            result: None,
            is_traced: false,
            is_uninterrupted: false,
            body,
        })
    }

    /// Assigns the initial values of the object's fields.
    pub(crate) fn field_values(&mut self, this: &hir::Expression) -> Result<Vec<hir::Statement>> {
        // They are outside of the constructor, so its parameters are not visible.
        let is_outside = |entry: &(&str, Name)| matches!(entry.1, Name::Outer(_));
        let outside = self.scope.iter().copied().filter(is_outside).collect();
        let scope = std::mem::replace(&mut self.scope, outside);
        let classes = self.classes;
        let mut body = Vec::new();
        let class = &classes.list[self.class.0];
        let mut blocks = class.source.instance_blocks.iter().peekable();
        for (index, field) in class.fields.iter().enumerate() {
            while let Some(block) = blocks.next_if(|block| block.field_count <= index) {
                body.push(self.member_block(block, false)?);
            }
            let (Some(member), Some(value)) = (field.member, &field.source.value) else {
                continue;
            };
            self.pending = Some(Pending {
                first: index,
                is_static: false,
            });
            let value = self.assigned_expression(value, field.ty);
            let value = value.map_err(|error| field.problem.clone().unwrap_or(error));
            let value = match value {
                Err(error) if classes.is_dependency(self.class) => {
                    self.pending = None;
                    self.scope = scope;
                    body.extend(self.unsupported(&error));
                    return Ok(body);
                }
                value => Box::new(value?),
            };
            let kind = hir::ExpressionKind::SetField(Box::new(this.clone()), member, value);
            body.push(hir::Statement::Expression(expression(field.ty.nir(), kind)));
        }
        for block in blocks {
            body.push(self.member_block(block, false)?);
        }
        self.pending = None;
        self.scope = scope;
        self.declare_pattern_variables(&mut body);
        Ok(body)
    }

    pub(crate) fn method(mut self, method: &'a Method) -> Result<hir::Function> {
        if let Some(problem) = &method.problem {
            return Err(problem.clone());
        }
        self.variables = self.classes.variables_of(self.class, method);
        if !method.is_static {
            self.declare_this();
        }
        self.result = match &method.result {
            Some(result) => Some(self.resolve(result)?),
            None => None,
        };
        let types = self.declare_parameters(&method.parameters)?;
        let parameter_count = self.locals.len();
        let mut body = match &method.body {
            Some(body) => self.block(body)?,
            None => Vec::new(),
        };
        if self.state.is_some() && method.result.is_some() {
            return method.position.semantic(format!(
                "method `{}` does not return a value on every path",
                method.name
            ));
        }
        let throws =
            self.classes
                .resolve_exceptions(&method.throws, self.class, &self.variables)?;
        self.check_thrown(&throws)?;
        let captured = self.load_captured();
        body.splice(0..0, captured);
        self.finish();
        Ok(hir::Function {
            name: format!(
                "{}.{}({types})",
                self.classes.list[self.class.0].name, method.name
            ),
            parameter_count,
            locals: self.hir_locals,
            result: self.result.map(JavaType::nir),
            is_traced: false,
            is_uninterrupted: false,
            body,
        })
    }

    pub(crate) fn declare(
        &mut self,
        name: &'a str,
        position: Position,
        ty: JavaType,
        is_final: bool,
    ) -> Result<LocalId> {
        self.require_new(name, position)?;
        let id = self.new_local(name, ty, is_final);
        self.scope.push((name, Name::Local(id)));
        Ok(id)
    }

    pub(crate) fn require_new(&self, name: &str, position: Position) -> Result<()> {
        let is_outside = |entry| matches!(entry, Name::Outer(outer) if self.surrounding.outers[outer].crosses_class);
        if self.visible(name).is_some_and(|entry| !is_outside(entry)) {
            return position.semantic(format!("variable `{name}` is already defined"));
        }
        Ok(())
    }

    pub(crate) fn new_local(&mut self, name: &str, ty: JavaType, is_final: bool) -> LocalId {
        let id = LocalId(self.locals.len());
        self.locals.push(Local {
            ty,
            is_final,
            is_pattern: false,
            constant: None,
            is_changed: false,
            is_captured: false,
        });
        self.hir_locals.push(hir::Local {
            name: name.to_owned(),
            ty: ty.nir(),
        });
        id
    }

    pub(crate) fn mark_pattern_variable(&mut self, local: LocalId) {
        self.locals[local.0].is_pattern = true;
    }

    /// Finds a name among the variables that are visible here.
    pub(crate) fn visible(&self, name: &str) -> Option<Name> {
        let name = without_number(name);
        let is_visible = |entry: &Name| match entry {
            Name::Local(local) => !self.locals[local.0].is_pattern || self.is_certain(*local),
            // Members of the class hide variables from outside of it.
            Name::Outer(outer) => {
                !self.surrounding.outers[*outer].crosses_class || !self.has_own_field(name)
            }
            Name::This | Name::BeingDeclared => true,
        };
        let mut entries = self.scope.iter().rev();
        entries.find_map(|&(other, entry)| (other == name && is_visible(&entry)).then_some(entry))
    }

    pub(crate) fn set_type(&mut self, local: LocalId, ty: JavaType) {
        self.locals[local.0].ty = ty;
        self.hir_locals[local.0].ty = ty.nir();
    }

    /// Remembers the value of a final variable if Java treats it as a constant.
    pub(crate) fn set_constant(&mut self, local: LocalId, value: &hir::Expression) {
        self.locals[local.0].constant = match &value.kind {
            hir::ExpressionKind::Constant(Constant::NullRef(_)) => None,
            kind @ (hir::ExpressionKind::Constant(_) | hir::ExpressionKind::DataArray(..)) => {
                Some(kind.clone())
            }
            _ => None,
        };
    }

    pub(crate) fn assign(&mut self, local: LocalId) {
        if let Some(assigned) = &mut self.state {
            if assigned.len() <= local.0 {
                assigned.resize(local.0 + 1, false);
            }
            assigned[local.0] = true;
        }
    }

    /// Evaluates a value into a new variable, for use after other statements.
    pub(crate) fn hold(
        &mut self,
        ty: JavaType,
        value: hir::Expression,
        statements: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let local = self.new_local("held", ty, true);
        self.assign(local);
        statements.push(hir::Statement::Declare(local, Some(value)));
        expression(ty.nir(), hir::ExpressionKind::Local(local))
    }

    /// The state to use for code that cannot be reached but may be written.
    pub(crate) fn all_assigned(&self) -> State {
        Some(vec![true; self.locals.len()])
    }

    /// Checks an array creation with given lengths.
    pub(crate) fn new_array(
        &mut self,
        name: &ast::TypeName,
        lengths: &'a [Expression],
    ) -> Result<(JavaType, hir::Expression)> {
        let ty = self.resolve(name)?;
        check_array(ty, name.position)?;
        let mut statements = Vec::new();
        let mut held = Vec::new();
        for length in lengths {
            let length = self.int(length, "an array length")?;
            held.push(self.hold(JavaType::Int, length, &mut statements));
        }
        let mut array = ty;
        for length in &held {
            statements.push(self.check_length(array, length));
            array = array.element().unwrap_or(array);
        }
        let array = self.allocate(ty, &held);
        Ok((ty, sequence(statements, array)))
    }

    /// Creates an array whose length is an `int`.
    /// Throws an exception if an array cannot have a length, or there is no memory for it. The
    /// latter is only noticed for large arrays.
    pub(crate) fn check_length(&self, array: JavaType, length: &hir::Expression) -> hir::Statement {
        let size = match array.element().map(JavaType::nir) {
            Some(Type::Bool | Type::I8) => 1,
            Some(Type::I16) => 2,
            Some(Type::I32 | Type::F32) => 4,
            _ => 8,
        };
        // Negative numbers are large as well, compared without a sign.
        let is_unusual = compare(
            IntPredicate::Uge,
            length.clone(),
            constant(Constant::I32(LARGE_LENGTH)),
        );
        let arguments = vec![length.clone(), constant(Constant::I32(size))];
        let types = [JavaType::Int, JavaType::Int];
        let check = self.library_call("$Throw", "checkLength", &types, arguments);
        hir::Statement::If {
            condition: is_unusual,
            then_body: vec![hir::Statement::Expression(check)],
            else_body: Vec::new(),
        }
    }

    pub(crate) fn array_of_length(
        &mut self,
        ty: JavaType,
        length: hir::Expression,
        position: Position,
    ) -> Result<hir::Expression> {
        check_array(ty, position)?;
        let mut statements = Vec::new();
        let length = self.hold(JavaType::Int, length, &mut statements);
        statements.push(self.check_length(ty, &length));
        let array = self.allocate(ty, &[length]);
        Ok(sequence(statements, array))
    }

    /// Creates an array, and arrays for its elements if there are more lengths.
    pub(crate) fn allocate(
        &mut self,
        ty: JavaType,
        lengths: &[hir::Expression],
    ) -> hir::Expression {
        let Some((length, inner)) = lengths.split_first() else {
            return constant(ty.zero());
        };
        self.classes.note_array(ty.erased());
        let length = Box::new(convert(length.clone(), JavaType::Int, JavaType::Long));
        let kind = hir::ExpressionKind::NewArray(ty.heap_type(), length);
        let array = expression(ty.nir(), kind);
        let (Some(element), false) = (ty.element(), inner.is_empty()) else {
            return array;
        };
        let mut statements = Vec::new();
        let array = self.hold(ty, array, &mut statements);
        let id = self.new_target_id();
        let value = self.allocate(element, inner);
        let filling = self.for_each_index(id, &array, |index| {
            vec![array_set(array.clone(), index, value, element)]
        });
        statements.extend(filling);
        sequence(statements, array)
    }

    /// Creates a loop over the indices of an array, which must not be null. The
    /// index is an `i64`.
    pub(crate) fn for_each_index(
        &mut self,
        id: LoopId,
        array: &hir::Expression,
        body: impl FnOnce(hir::Expression) -> Vec<hir::Statement>,
    ) -> [hir::Statement; 2] {
        let local = self.new_local("index", JavaType::Long, false);
        let index = expression(Type::I64, hir::ExpressionKind::Local(local));
        let length = hir::ExpressionKind::ArrayLength(Box::new(array.clone()));
        let next = hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Add,
            Box::new(index.clone()),
            Box::new(constant(Constant::I64(1))),
        );
        let next = Box::new(expression(Type::I64, next));
        let step = expression(Type::I64, hir::ExpressionKind::Assign(local, next));
        let condition = compare(
            IntPredicate::Slt,
            index.clone(),
            expression(Type::I64, length),
        );
        [
            hir::Statement::Declare(local, Some(constant(Constant::I64(0)))),
            hir::Statement::Loop(hir::Loop {
                id,
                condition: Some(condition),
                is_condition_last: false,
                body: body(index),
                update: vec![hir::Statement::Expression(step)],
            }),
        ]
    }

    /// Checks an array given by its elements.
    pub(crate) fn elements(
        &mut self,
        ty: JavaType,
        elements: &'a [Expression],
        position: Position,
    ) -> Result<hir::Expression> {
        let Some(element) = ty.element() else {
            return position.semantic(format!("{ty} is not an array"));
        };
        self.classes.note_array(ty.erased());
        let length = i64::try_from(elements.len()).unwrap_or(i64::MAX);
        let length = Box::new(constant(Constant::I64(length)));
        let kind = hir::ExpressionKind::NewArray(ty.heap_type(), length);
        let mut statements = Vec::new();
        let array = self.hold(ty, expression(ty.nir(), kind), &mut statements);
        for (index, value) in (0..).zip(elements) {
            let value = self.assigned_expression(value, element)?;
            let index = constant(Constant::I64(index));
            statements.push(array_set(array.clone(), index, value, element));
        }
        Ok(sequence(statements, array))
    }

    /// Checks an expression that must have a value.
    pub(crate) fn expression(
        &mut self,
        source: &'a Expression,
    ) -> Result<(JavaType, hir::Expression)> {
        let position = source.position;
        let (ty, mut checked) = match &source.kind {
            ExpressionKind::Literal(literal) => {
                let (ty, value) = match *literal {
                    Literal::Boolean(value) => (JavaType::Boolean, Constant::Bool(value)),
                    Literal::Char(value) => (JavaType::Char, Constant::I16(value.cast_signed())),
                    Literal::Int(value) => (JavaType::Int, Constant::I32(value)),
                    Literal::Long(value) => (JavaType::Long, Constant::I64(value)),
                    Literal::Float(value) => (JavaType::Float, Constant::F32(value)),
                    Literal::Double(value) => (JavaType::Double, Constant::F64(value)),
                    Literal::Null => (JavaType::Null, JavaType::Null.zero()),
                    Literal::Text(ref units) => return Ok((JavaType::String, string(units))),
                };
                (ty, constant(value))
            }
            ExpressionKind::Name(path) => self.named(path, position)?,
            ExpressionKind::This => (self.classes.class_type(self.class), self.this(position)?),
            ExpressionKind::Super => {
                let this = self.this(position)?;
                let supertypes = &self.classes.list[self.class.0].supertypes;
                let own = self.classes.class_type(self.class);
                let ty = supertypes.first().copied().unwrap_or(own);
                (ty, as_type(this, ty))
            }
            ExpressionKind::New(name, arguments) => self.new_object(position, name, arguments)?,
            ExpressionKind::NewAnonymous {
                ty,
                arguments,
                class,
            } => self.anonymous(position, ty, arguments, class)?,
            ExpressionKind::QualifiedNew {
                outer,
                ty,
                arguments,
            } => self.qualified_new(position, outer, ty, arguments)?,
            ExpressionKind::OuterThis(path) => self.outer_this(path, position)?,
            ExpressionKind::ClassLiteral(name) => self.class_literal(name.as_ref())?,
            ExpressionKind::Lambda(_) | ExpressionKind::MethodReference(_) => {
                return position
                    .semantic("a function can only be used where its interface is known");
            }
            ExpressionKind::Member(value, name) => {
                if let Some(variable) = self.own_field(value, name) {
                    let path = ["this".to_owned(), name.clone()];
                    return self.read(variable, &path, position);
                }
                let is_super = matches!(value.kind, ExpressionKind::Super);
                let (ty, value) = self.expression(value)?;
                self.member_of(position, (ty, value), name, is_super)?
            }
            ExpressionKind::Index(array, index) => {
                let mut statements = Vec::new();
                let (array, index, ty) = self.element(array, index, &mut statements)?;
                statements.extend(self.check_element(&array, &index)?);
                (ty, sequence(statements, array_get(array, index, ty)))
            }
            ExpressionKind::NewArray(name, lengths) => self.new_array(name, lengths)?,
            ExpressionKind::Elements(Some(name), elements) => {
                let ty = self.resolve(name)?;
                check_array(ty, name.position)?;
                (ty, self.elements(ty, elements, position)?)
            }
            ExpressionKind::Elements(None, _) => {
                return position.semantic("`{...}` needs a variable with an array type");
            }
            ExpressionKind::Switch(switch) => self.switch_expression(position, switch, None)?,
            ExpressionKind::EnumConstant {
                name,
                ordinal,
                arguments,
                body,
            } => self.enum_constant(position, (name, *ordinal), arguments, body.as_deref())?,
            ExpressionKind::Call { name, .. }
            | ExpressionKind::MethodCall { name, .. }
            | ExpressionKind::SuperCall { name, .. } => match self.call(source)? {
                (Some(ty), call) => (ty, call),
                (None, _) => {
                    return position.semantic(format!("`{name}` does not return a value"));
                }
            },
            ExpressionKind::Unary(op, operand) if *op != UnaryOp::Not => {
                let operand = self.expression(operand)?;
                let (ty, operand) = self.unbox(operand);
                unary(position, *op, ty, operand)?
            }
            ExpressionKind::Binary(BinaryOp::And | BinaryOp::Or, ..)
            | ExpressionKind::Unary(..)
            | ExpressionKind::InstanceOf { .. } => {
                let (value, if_true, if_false) = self.condition(source)?;
                self.state = merge(if_true, if_false);
                (JavaType::Boolean, value)
            }
            ExpressionKind::Binary(BinaryOp::Add, ..) => match self.joined(source)? {
                Joined::Value(ty, value) => (ty, value),
                Joined::Text(pieces) => (JavaType::String, self.text(pieces, position)?),
            },
            ExpressionKind::Binary(op, lhs, rhs) => {
                let lhs = self.expression(lhs)?;
                let rhs = self.expression(rhs)?;
                self.binary(position, *op, lhs, rhs)?
            }
            ExpressionKind::Assign {
                target,
                op: None,
                value,
            } => self.assignment(target, value)?,
            ExpressionKind::Assign {
                target,
                op: Some(op),
                value,
            } => self.update(target, false, |checker, ty, previous| {
                if ty == JavaType::String && *op == BinaryOp::Add {
                    let mut pieces = vec![Piece::Value(ty, previous)];
                    add_pieces(checker.joined(value)?, position, &mut pieces)?;
                    return checker.text(pieces, position);
                }
                let value = checker.expression(value)?;
                let (result, mut value) = checker.binary(position, *op, (ty, previous), value)?;
                value.location = checker.location(position);
                if ty.is_reference() && result.boxed() != Some(ty) {
                    return position.semantic(format!("cannot convert {result} to {ty}"));
                }
                Ok(if ty.is_reference() {
                    checker.adapt(value, result, ty)
                } else {
                    convert(value, result, ty)
                })
            })?,
            ExpressionKind::Step {
                target,
                is_increment,
                is_prefix,
            } => self.update(target, !is_prefix, |checker, ty, previous| {
                let Some(primitive) = ty.primitive().filter(|ty| ty.is_numeric()) else {
                    return position.semantic("`++` and `--` need a numeric variable");
                };
                let op = if *is_increment {
                    BinaryOp::Add
                } else {
                    BinaryOp::Subtract
                };
                let one = (JavaType::Int, constant(Constant::I32(1)));
                let (result, next) = checker.binary(position, op, (ty, previous), one)?;
                let next = convert(next, result, primitive);
                Ok(checker.adapt(next, primitive, ty))
            })?,
            ExpressionKind::Cast(name, operand) => {
                let ty = self.resolve(name)?;
                if let ExpressionKind::Switch(switch) = &operand.kind {
                    // The cast applies to each result.
                    let expected = Some(Expected::Cast(ty));
                    return self.switch_expression(operand.position, switch, expected);
                }
                if needs_target(operand) {
                    return Ok((ty, self.assigned_expression(operand, ty)?));
                }
                let (from, operand) = self.expression(operand)?;
                (ty, self.cast(operand, from, ty, position)?)
            }
            ExpressionKind::Conditional(..) => {
                let (ty, value, _) = self.conditional(source, None)?;
                (ty, value)
            }
        };
        checked.location = self.location(position);
        Ok((ty, checked))
    }

    pub(crate) fn local(&self, local: LocalId) -> (JavaType, hir::Expression) {
        let Local { ty, constant, .. } = &self.locals[local.0];
        let kind = constant
            .clone()
            .unwrap_or(hir::ExpressionKind::Local(local));
        (*ty, expression(ty.nir(), kind))
    }

    /// Checks a value that is assigned to a variable of type `ty`, or used in the
    /// same way.
    pub(crate) fn assigned_expression(
        &mut self,
        source: &'a Expression,
        ty: JavaType,
    ) -> Result<hir::Expression> {
        if let ExpressionKind::Elements(None, elements) = &source.kind {
            return self.elements(ty, elements, source.position);
        }
        if let ExpressionKind::Lambda(_) | ExpressionKind::MethodReference(_) = &source.kind {
            return self.function(source, ty);
        }
        if let ExpressionKind::Switch(switch) = &source.kind {
            let expected = Some(Expected::Assignment(ty));
            let (_, value) = self.switch_expression(source.position, switch, expected)?;
            return Ok(value);
        }
        if matches!(source.kind, ExpressionKind::Conditional(..)) && ty.is_reference() {
            let (from, value, is_converted) = self.conditional(source, Some(ty))?;
            return if is_converted {
                Ok(value)
            } else {
                self.assignable(value, from, ty, source.position)
            };
        }
        self.expect(source, Context::Type(ty));
        let (from, value) = self.expression(source)?;
        self.assignable(value, from, ty, source.position)
    }

    /// Sets what is known about the type of an expression, if it can use that.
    fn expect(&mut self, source: &Expression, expected: Context) {
        if matches!(
            source.kind,
            ExpressionKind::Call { .. }
                | ExpressionKind::MethodCall { .. }
                | ExpressionKind::SuperCall { .. }
                | ExpressionKind::New(..)
        ) {
            self.expected = expected;
        }
    }

    /// Checks `?:`. If its results are neither all numbers nor all boolean, each is converted
    /// to `expected` on its own, if that is given; also returns whether that is so.
    fn conditional(
        &mut self,
        source: &'a Expression,
        expected: Option<JavaType>,
    ) -> Result<(JavaType, hir::Expression, bool)> {
        let ExpressionKind::Conditional(condition, then_value, else_value) = &source.kind else {
            if let (true, Some(ty)) = (
                needs_target(source) || matches!(source.kind, ExpressionKind::Switch(_)),
                expected,
            ) {
                return Ok((ty, self.assigned_expression(source, ty)?, true));
            }
            if let Some(expected) = expected {
                self.expect(source, Context::Type(expected));
            }
            let (ty, value) = self.expression(source)?;
            return Ok((ty, value, false));
        };
        let position = source.position;
        let (condition, if_true, if_false) = self.condition(condition)?;
        self.state = if_true;
        let (then_type, mut then_checked, then_converted) =
            self.conditional(then_value, expected)?;
        let after_then = std::mem::replace(&mut self.state, if_false);
        let (else_type, mut else_checked, else_converted) =
            self.conditional(else_value, expected)?;
        self.state = merge(after_then, self.state.take());

        let mut is_converted = then_converted || else_converted;
        let mut ty = None;
        if then_type == else_type {
            ty = Some(then_type);
        } else if let (Some(left), Some(right)) = (then_type.primitive(), else_type.primitive()) {
            let left = (left, integer_value(&then_checked));
            ty = conditional_type(left, (right, integer_value(&else_checked)));
        }
        if is_converted {
            ty = None;
        }
        let ty = match (ty, expected) {
            (Some(ty), _) => ty,
            (None, Some(expected)) => {
                if !then_converted {
                    let position = then_value.position;
                    then_checked = self.assignable(then_checked, then_type, expected, position)?;
                }
                if !else_converted {
                    let position = else_value.position;
                    else_checked = self.assignable(else_checked, else_type, expected, position)?;
                }
                is_converted = true;
                expected
            }
            (None, None) => match then_type.common(else_type) {
                Some(ty) => ty,
                None => {
                    return position
                        .unsupported(format!("`?:` between {then_type} and {else_type}"));
                }
            },
        };
        if !is_converted {
            then_checked = self.fit(then_checked, then_type, ty);
            else_checked = self.fit(else_checked, else_type, ty);
        }
        let kind = hir::ExpressionKind::Conditional(
            Box::new(condition),
            Box::new(then_checked),
            Box::new(else_checked),
        );
        let mut value = fold(expression(ty.nir(), kind));
        value.location = self.location(position);
        Ok((ty, value, is_converted))
    }

    /// Converts a result of `?:` or `switch` to the type of all results. Constants may
    /// become narrower.
    pub(crate) fn fit(
        &mut self,
        value: hir::Expression,
        from: JavaType,
        to: JavaType,
    ) -> hir::Expression {
        if from.is_reference() || to.is_reference() {
            self.adapt(value, from, to)
        } else {
            convert(value, from, to)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_library_compiles() {
        let tokens = lexer::tokenize("class T {}", 0).unwrap();
        let program = [parser::parse(tokens, Origin::Program).unwrap()];
        let tokens = lexer::tokenize(LIBRARY, LIBRARY_FILE).unwrap();
        let library = parser::parse(tokens, Origin::Library).unwrap();
        let classes = Classes::new(&program, &library).unwrap_or_else(|error| panic!("{error}"));
        classes.request_library();
        let program = assemble(&classes, "T", &["T.java".to_owned()]).unwrap_or_else(|error| {
            let line = LIBRARY.lines().nth(error.line as usize - 1);
            panic!("{error}: {}", line.unwrap_or_default());
        });
        assert!(program.functions.len() > 1000);
        let module = hir::lower(&program).unwrap();
        neon_nir::verify_module(&module).unwrap_or_else(|errors| panic!("{errors}"));
    }
}
