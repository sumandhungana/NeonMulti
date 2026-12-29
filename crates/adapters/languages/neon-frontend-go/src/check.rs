//! Checks the declarations of a program and what names mean.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;

use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex, GlobalIndex, LocalId, LoopId};
use neon_nir::{Constant, HeapTypeId, SourceFileId, SourceLocation, Type};

use crate::ast::{self, InterfaceElement, TypeKind};
use crate::error::{GoError, Position};
use crate::functions::{Callable, Capture, Captured};
use crate::generics::{self, Generic, GenericKind, Instance, receiver_names};
use crate::helpers::{Helper, Intrinsic};
use crate::lists::zero_constant;
use crate::panics::{Deferring, Panics};
use crate::statements::Target;
use crate::types::{Field, GoType, Interface, Method, Origin, Signature, Types, Unusable, Value};
use crate::{lexer, parser};

pub(crate) type Result<T> = std::result::Result<T, GoError>;

/// How deeply expressions may nest, along with the declarations that they lead to.
const MAXIMUM_DEPTH: usize = 400;

/// Functions written in Go that are added to programs which need them.
const LIBRARY: &str = concat!(
    include_str!("../library/text.go"),
    include_str!("../library/fmt.go"),
    include_str!("../library/map.go"),
    include_str!("../library/goroutine.go"),
    include_str!("../library/channel.go")
);

/// Names that Go declares but that mean something not supported yet.
const UNSUPPORTED: &[&str] = &[
    "complex",
    "complex128",
    "complex64",
    "imag",
    "max",
    "min",
    "print",
    "println",
    "real",
];

/// What a name stands for.
#[derive(Debug, Clone)]
pub(crate) enum Entity {
    Type(GoType),
    /// A type of the package, by its position in [`Checker::package_types`].
    PackageType(usize),
    Constant(GoType, Value),
    /// By their positions in [`Checker::generics`].
    GenericType(usize),
    GenericFunction(usize),
    /// A constant of the package, by its position in [`Checker::constants`].
    PackageConstant(usize),
    Iota,
    Nil,
    /// The first of the variables in HIR that hold the parts of the value.
    Variable(LocalId, GoType),
    /// The variable in HIR that holds the object for a variable that something refers to.
    Boxed(LocalId, GoType),
    /// A variable of the package, by its position in [`Checker::variables`].
    PackageVariable(usize),
    /// A function, by its position in [`Checker::functions`].
    Function(usize),
    /// A package, by the position of its import, and how the names of its functions begin in the
    /// library.
    Package(usize, &'static str),
    Builtin(Builtin),
}

/// A function that is part of the language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Builtin {
    Append,
    Capacity,
    Copy,
    Length,
    Make,
    New,
    Panic,
    Recover,
    Delete,
    Clear,
    Close,
}

struct PackageType<'a> {
    spec: &'a ast::TypeSpec,
    state: TypeState,
}

#[derive(Clone, Copy)]
enum TypeState {
    Unknown,
    /// What it means is being found out. It has a position in [`Types`] unless it is only
    /// another name.
    InProgress(Option<usize>),
    Known(GoType),
}

struct PackageConstant<'a> {
    name: &'a ast::Name,
    spec: &'a ast::ConstantSpec,
    /// Its position among the names of the declaration.
    index: usize,
    state: ConstantState,
}

#[derive(Clone)]
enum ConstantState {
    Unknown,
    /// Its value is being computed, so it must not depend on itself.
    InProgress,
    Known(GoType, Value),
}

struct PackageVariable {
    /// The position in [`Checker::initializers`].
    initializer: usize,
    /// Its type and the first of the global variables for the parts of its value, once known.
    global: Option<(GoType, GlobalIndex)>,
}

/// Variables of the package that get their values together.
struct Initializer<'a> {
    names: Vec<&'a ast::Name>,
    /// The position of the variable for each name except `_`.
    variables: Vec<Option<usize>>,
    ty: Option<&'a ast::Type>,
    /// One value for each name, a call for all of them, or nothing.
    values: &'a [ast::Expression],
    state: InitializerState,
    references: BTreeSet<Reference>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InitializerState {
    Unknown,
    InProgress,
    /// The function that assigns the values.
    Known(FunctionIndex),
}

/// Something in the package whose initial value or code depends on variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Reference {
    Function(usize),
    Variable(usize),
}

/// A function that is only created when something needs it.
pub(crate) enum Pending<'a> {
    Library(&'a ast::Function),
    Helper(Helper),
    Instance(Instance<'a>),
}

/// The function being checked.
#[derive(Default)]
pub(crate) struct Frame {
    /// Names declared in it, innermost block last.
    pub(crate) scopes: Vec<HashMap<String, Entity>>,
    pub(crate) locals: Vec<hir::Local>,
    /// Variables that nothing has used so far.
    pub(crate) unused: BTreeMap<LocalId, ast::Name>,
    pub(crate) results: Vec<GoType>,
    /// The types that names of generic code mean.
    pub(crate) types: HashMap<String, GoType>,
    /// The results, if they have names.
    pub(crate) result_variables: Vec<(String, Entity)>,
    /// Where the variables were declared.
    pub(crate) declared: BTreeMap<LocalId, Position>,
    /// Whether it is a function literal, which can use the variables of the function around it.
    pub(crate) is_literal: bool,
    /// The variables of other functions that it uses.
    pub(crate) captures: Vec<Capture>,
    pub(crate) captured: Captured,
    /// The loops and switches around the current statement.
    pub(crate) targets: Vec<Target>,
    pub(crate) next_loop: usize,
    /// The labels seen so far, and whether they were used.
    pub(crate) labels: HashMap<String, (Position, bool)>,
    /// Its position in [`Checker::functions`].
    pub(crate) function: usize,
    /// What it needs if it uses `defer`.
    pub(crate) deferring: Option<Deferring>,
    /// The results without names if it does.
    pub(crate) hidden_results: Vec<Entity>,
    /// The variable with the panic that `recover` ends.
    pub(crate) recovery: Option<LocalId>,
    /// Whether it belongs to the library, which does not see the names of the program.
    pub(crate) is_library: bool,
}

pub(crate) struct Checker<'a> {
    pub(crate) types: Types,
    package: HashMap<&'a str, Entity>,
    package_types: Vec<PackageType<'a>>,
    /// How many types are being found out.
    pub(crate) unknown_types: usize,
    pub(crate) generics: Vec<Generic<'a>>,
    pub(crate) library_generics: HashMap<String, usize>,
    /// Generic types and functions for certain types.
    pub(crate) type_instances: HashMap<Origin, GoType>,
    pub(crate) function_instances: HashMap<Origin, usize>,
    /// The types among them whose methods are not declared yet, and how many others led to them.
    pub(crate) new_instances: Vec<(Position, GoType, Origin, usize)>,
    /// How many instances led to the code that is being checked.
    pub(crate) instance_depth: usize,
    /// Types for generic code and maps that are checked once all methods are known.
    pub(crate) unchecked: Vec<(Position, usize, Vec<GoType>)>,
    pub(crate) unchecked_keys: Vec<(Position, GoType)>,
    /// Whether everything in the package is declared.
    pub(crate) is_declared: bool,
    /// Whether only generic code is checked, and nothing is created.
    pub(crate) is_only_checking: bool,
    /// Whether the next type may be an interface that only limits other types.
    pub(crate) allows_constraints: bool,
    constants: Vec<PackageConstant<'a>>,
    variables: Vec<PackageVariable>,
    initializers: Vec<Initializer<'a>>,
    pub(crate) globals: Vec<hir::Global>,
    /// Global variables for all results of a function but the first part, by the position
    /// among the parts and the type. The caller reads them right after a call.
    results: HashMap<(usize, Type), GlobalIndex>,
    pub(crate) functions: Vec<Signature>,
    /// The types of the receivers of methods, by the positions of these.
    pub(crate) receivers: HashMap<usize, GoType>,
    /// The methods of defined types, by the positions of these and the name.
    pub(crate) methods: HashMap<(usize, String), usize>,
    /// The code of each function, once it exists.
    pub(crate) code: Vec<Option<hir::Function>>,
    /// The functions that are used as values, by their signatures, and the types of the objects.
    pub(crate) callables: BTreeMap<usize, BTreeMap<Callable, HeapTypeId>>,
    /// Function literals by the function around them and where they are.
    pub(crate) literals: HashMap<(usize, Position), usize>,
    /// Those of the declaration that is being checked.
    pub(crate) new_literals: HashSet<usize>,
    /// Where variables are declared that need an object, because something refers to them.
    pub(crate) boxed: HashSet<Position>,
    pub(crate) library: &'a ast::File,
    library_types: HashMap<String, GoType>,
    /// The methods that are called through interfaces.
    pub(crate) dynamic_methods: Vec<Method>,
    /// Deferred calls: the function and the type that HIR gives its result.
    pub(crate) deferred: Vec<(usize, Option<Type>)>,
    /// The functions that use `recover`.
    pub(crate) recovering: HashSet<usize>,
    /// What panics need if they are exceptions.
    pub(crate) panics: Option<Panics>,
    helpers: HashMap<Helper, usize>,
    pub(crate) pending: Vec<(usize, Pending<'a>)>,
    /// Whether each import was used.
    pub(crate) used_imports: Vec<bool>,
    pub(crate) iota: Option<usize>,
    /// What the current declaration of the package refers to.
    pub(crate) references: BTreeSet<Reference>,
    depth: usize,
    /// The functions around the one being checked, outermost first.
    pub(crate) outer: Vec<Frame>,
    pub(crate) frame: Frame,
}

/// Whether a function is only compiled for certain types.
fn is_generic(function: &ast::Function) -> bool {
    let receiver = function.receiver.as_ref().and_then(receiver_names);
    !function.type_parameters.is_empty() || receiver.is_some()
}

fn new_checker<'a>(
    file: &ast::File,
    library: &'a ast::File,
    is_only_checking: bool,
) -> Checker<'a> {
    Checker {
        types: Types::default(),
        package: HashMap::new(),
        package_types: Vec::new(),
        unknown_types: 0,
        generics: Vec::new(),
        library_generics: HashMap::new(),
        type_instances: HashMap::new(),
        function_instances: HashMap::new(),
        new_instances: Vec::new(),
        instance_depth: 0,
        unchecked: Vec::new(),
        unchecked_keys: Vec::new(),
        is_declared: false,
        is_only_checking,
        allows_constraints: false,
        constants: Vec::new(),
        variables: Vec::new(),
        initializers: Vec::new(),
        globals: Vec::new(),
        results: HashMap::new(),
        functions: Vec::new(),
        receivers: HashMap::new(),
        methods: HashMap::new(),
        code: Vec::new(),
        callables: BTreeMap::new(),
        literals: HashMap::new(),
        new_literals: HashSet::new(),
        boxed: HashSet::new(),
        library,
        library_types: HashMap::new(),
        dynamic_methods: Vec::new(),
        deferred: Vec::new(),
        recovering: HashSet::new(),
        panics: None,
        helpers: HashMap::new(),
        pending: Vec::new(),
        used_imports: vec![false; file.imports.len()],
        iota: None,
        references: BTreeSet::new(),
        depth: 0,
        outer: Vec::new(),
        frame: Frame::default(),
    }
}

/// Checks a program and turns it into HIR.
pub(crate) fn check(path: &str, file: &ast::File) -> Result<hir::Program> {
    let library = parser::parse(lexer::tokenize(LIBRARY, true)?)?;
    let mut used_imports = Vec::new();
    if file.functions.iter().any(is_generic)
        || file.types.iter().any(|spec| !spec.parameters.is_empty())
    {
        let mut checker = new_checker(file, &library, true);
        checker.declare_package(file)?;
        if file.has_defer {
            checker.enable_panics()?;
        }
        checker.check_generics(file)?;
        used_imports = checker.used_imports;
    }
    let mut checker = new_checker(file, &library, false);
    for (is_used, other) in checker.used_imports.iter_mut().zip(used_imports) {
        *is_used |= other;
    }
    checker.declare_package(file)?;
    if file.has_defer {
        checker.enable_panics()?;
    }
    for index in 0..checker.constants.len() {
        let position = checker.constants[index].name.position;
        checker.package_constant(index, position)?;
    }
    for index in 0..checker.initializers.len() {
        let position = checker.initializers[index].names[0].position;
        checker.initializer(index, position)?;
    }

    let mut functions = Vec::new();
    let mut main = None;
    let mut references = HashMap::new();
    for (index, function) in file.functions.iter().enumerate() {
        if is_generic(function) {
            continue;
        }
        match &*function.name.text {
            _ if function.receiver.is_some() => {}
            "init" => functions.push(FunctionIndex(index)),
            "main" => main = Some(FunctionIndex(index)),
            _ => {}
        }
        checker.references.clear();
        checker.function(index, function, false, &generics::Types::new())?;
        references.insert(index, mem::take(&mut checker.references));
    }
    checker.run_instances(&mut references)?;
    for (import, is_used) in file.imports.iter().zip(&checker.used_imports) {
        if !is_used && import.name.as_ref().is_none_or(|name| name.text != "_") {
            let message = format!("{:?} imported and not used", import.path);
            return import.position.semantic(message);
        }
    }
    let Some(main) = main else {
        let start = Position {
            line: 1,
            column: 1,
            is_library: false,
        };
        return start.semantic("function main is undeclared in the main package");
    };
    let mut entry = vec![checker.zero_function()];
    entry.extend(checker.initialization_order(&references)?);
    entry.extend(functions);
    entry.push(main);
    let entry = checker.start_function("main.<start>", &entry)?;
    let threads = if file.has_go {
        Some(checker.goroutine_functions()?)
    } else {
        None
    };
    let mut late = Vec::new();
    let mut variety = 0;
    // Some code depends on everything else.
    let is_early = |(_, pending): &(usize, Pending<'_>)| match pending {
        Pending::Helper(helper) => !helper.is_late(),
        Pending::Library(_) | Pending::Instance(_) => true,
    };
    loop {
        let Some(last) = checker.pending.len().checked_sub(1) else {
            // It is created again if there is more that it depends on by now.
            let current = checker.variety();
            if current == variety {
                break;
            }
            variety = current;
            checker.pending = mem::take(&mut late);
            continue;
        };
        let next = checker.pending.iter().rposition(is_early).unwrap_or(last);
        let (index, pending) = checker.pending.remove(next);
        match pending {
            Pending::Library(function) => {
                checker.function(index, function, true, &generics::Types::new())?;
            }
            Pending::Instance(instance) => checker.run_instance(index, &instance)?,
            Pending::Helper(helper) => {
                if helper.is_late() {
                    late.push((index, Pending::Helper(helper)));
                }
                checker.frame = Frame::default();
                checker.frame.is_library = true;
                let code = checker.helper_code(helper)?;
                checker.code[index] = Some(code);
            }
        }
    }
    for (index, code) in checker.code.iter_mut().enumerate() {
        code.get_or_insert_with(|| Checker::empty_function(index));
    }
    Ok(hir::Program {
        name: "main".to_owned(),
        source_files: vec![path.to_owned(), "library/text.go".to_owned()],
        functions: checker.code.into_iter().flatten().collect(),
        heap_types: checker.types.heap_types,
        globals: checker.globals,
        entry,
        exception_type: checker.panics.map(|panics| panics.record),
        call_stack: None,
        threads,
    })
}

impl<'a> Checker<'a> {
    // Declarations of the package

    fn declare_package(&mut self, file: &'a ast::File) -> Result<()> {
        for (index, import) in file.imports.iter().enumerate() {
            let Some(package) = crate::packages::find(&import.path) else {
                let feature = format!("the package {:?}", import.path);
                return import.position.unsupported(feature);
            };
            let name = import.name.as_ref().map_or(package, |name| &name.text);
            let entity = Entity::Package(index, package);
            self.declare_in_package(name, import.position, entity)?;
        }
        for spec in &file.types {
            check_name(&spec.name)?;
            if !spec.parameters.is_empty() {
                let entity = Entity::GenericType(self.generics.len());
                let name = &*spec.name.text;
                let methods = file.functions.iter().filter(|function| {
                    let receiver = function.receiver.as_ref().and_then(receiver_names);
                    receiver.is_some_and(|(base, _)| base == name)
                });
                let kind = GenericKind::Type(spec, methods.collect());
                let generic = Generic::new(name, &spec.parameters, kind, false);
                self.generics.push(generic);
                self.declare_in_package(name, spec.name.position, entity)?;
                continue;
            }
            let entity = Entity::PackageType(self.package_types.len());
            self.package_types.push(PackageType {
                spec,
                state: TypeState::Unknown,
            });
            self.declare_in_package(&spec.name.text, spec.name.position, entity)?;
        }
        for spec in &file.constants {
            for (index, name) in spec.names.iter().enumerate() {
                check_name(name)?;
                let entity = Entity::PackageConstant(self.constants.len());
                self.constants.push(PackageConstant {
                    name,
                    spec,
                    index,
                    state: ConstantState::Unknown,
                });
                self.declare_in_package(&name.text, name.position, entity)?;
            }
            check_count(spec)?;
        }
        for spec in &file.variables {
            self.declare_variables(spec)?;
        }
        for (index, function) in file.functions.iter().enumerate() {
            let name = &*function.name.text;
            if function.receiver.is_some() {
                continue;
            }
            let signature = &function.signature;
            if matches!(name, "init" | "main")
                && !(signature.parameters.is_empty() && signature.results.is_empty())
            {
                let message = format!("func {name} must have no arguments and no return values");
                return function.name.position.semantic(message);
            }
            if matches!(name, "init" | "main") && !function.type_parameters.is_empty() {
                let message = format!("func {name} must have no type parameters");
                return function.name.position.semantic(message);
            }
            if !function.type_parameters.is_empty() {
                let entity = Entity::GenericFunction(self.generics.len());
                let kind = GenericKind::Function(function);
                let generic = Generic::new(name, &function.type_parameters, kind, false);
                self.generics.push(generic);
                self.declare_in_package(name, function.name.position, entity)?;
                continue;
            }
            if name != "init" {
                let entity = Entity::Function(index);
                self.declare_in_package(name, function.name.position, entity)?;
            }
        }
        // Types can only be found once all names are known. Constants in them can refer to
        // functions, though only to report an error.
        let count = file.functions.len();
        self.functions = vec![Signature::default(); count];
        self.code.resize_with(count, || None);
        let mut types = Vec::new();
        for index in 0..self.package_types.len() {
            let name = &self.package_types[index].spec.name;
            types.push((name.position, self.package_type(index, name.position)?));
        }
        for (position, ty) in types {
            self.check_type(position, ty)?;
        }
        for (index, function) in file.functions.iter().enumerate() {
            if is_generic(function) {
                if let Some((name, _)) = function.receiver.as_ref().and_then(receiver_names)
                    && !matches!(self.lookup(name), Some(Entity::GenericType(_)))
                {
                    let message = format!("{name} is not a generic type");
                    return function.name.position.semantic(message);
                }
                continue;
            }
            self.functions[index] = self.signature(&function.signature)?;
            if let Some(receiver) = &function.receiver {
                self.declare_method(index, &function.name, receiver)?;
            }
        }
        self.finish_declarations()
    }

    fn declare_method(
        &mut self,
        index: usize,
        name: &ast::Name,
        receiver: &ast::Parameter,
    ) -> Result<()> {
        let position = receiver.ty.position;
        let ty = self.ty(&receiver.ty)?;
        let base = match ty {
            GoType::Pointer(_) => self.types.target(ty).unwrap_or(ty),
            _ => ty,
        };
        let shown = self.types.name(base);
        let Some(defined) = base.defined_index() else {
            return position.semantic(format!("invalid receiver type {shown}"));
        };
        if self.types.is_from_library(defined) {
            let message = format!("cannot define new methods on non-local type {shown}");
            return position.semantic(message);
        }
        if self.types.target(base).is_some() || self.types.methods(base).is_some() {
            let message = format!("invalid receiver type {shown} (pointer or interface type)");
            return position.semantic(message);
        }
        self.receivers.insert(index, ty);
        if name.text == "_" {
            return Ok(());
        }
        let fields = self.types.fields(base).unwrap_or_default();
        if fields.iter().any(|field| field.name == name.text) {
            let message = format!("field and method with the same name {}", name.text);
            return name.position.semantic(message);
        }
        let key = (defined, name.text.clone());
        if self.methods.insert(key, index).is_some() {
            let message = format!("method {shown}.{} already declared", name.text);
            return name.position.semantic(message);
        }
        Ok(())
    }

    // Types

    /// Returns what a type of the package means, and finds that out if it is not known yet.
    pub(crate) fn package_type(&mut self, index: usize, position: Position) -> Result<GoType> {
        let spec = self.package_types[index].spec;
        match self.package_types[index].state {
            TypeState::Known(ty) => return Ok(ty),
            TypeState::InProgress(Some(defined)) => return Ok(GoType::Named(defined)),
            TypeState::InProgress(None) => {
                let message = format!("invalid recursive type {}", spec.name.text);
                return position.semantic(message);
            }
            TypeState::Unknown => {}
        }
        let defined = (!spec.is_alias).then(|| self.types.define(&spec.name.text, false));
        self.package_types[index].state = TypeState::InProgress(defined);
        // It does not see the names of the function that uses it.
        let frame = mem::take(&mut self.frame);
        self.unknown_types += 1;
        self.allows_constraints = true;
        let ty = self.nested(position, |checker| checker.ty(&spec.ty))?;
        self.unknown_types -= 1;
        self.frame = frame;
        let ty = match defined {
            Some(defined) => {
                self.types.complete(defined, ty);
                self.types.defined(defined)
            }
            None => ty,
        };
        self.package_types[index].state = TypeState::Known(ty);
        Ok(ty)
    }

    /// Declares a type within a function.
    pub(crate) fn local_type(&mut self, spec: &ast::TypeSpec) -> Result<()> {
        let position = spec.name.position;
        if !spec.parameters.is_empty() {
            return position.unsupported("generic types in functions");
        }
        if spec.is_alias {
            let ty = self.ty(&spec.ty)?;
            return self.declare(&spec.name, Entity::Type(ty));
        }
        // It can refer to itself.
        let defined = self.types.define(&spec.name.text, false);
        self.declare(&spec.name, Entity::Type(GoType::Named(defined)))?;
        self.unknown_types += 1;
        let ty = self.ty(&spec.ty)?;
        self.unknown_types -= 1;
        self.types.complete(defined, ty);
        let ty = self.types.defined(defined);
        self.check_type(position, ty)?;
        if let Some(scope) = self.frame.scopes.last_mut()
            && spec.name.text != "_"
        {
            scope.insert(spec.name.text.clone(), Entity::Type(ty));
        }
        Ok(())
    }

    /// Reports a type that has no values.
    pub(crate) fn check_type(&mut self, position: Position, ty: GoType) -> Result<()> {
        match self.types.check(ty) {
            Ok(()) => Ok(()),
            Err(Unusable::Recursive(ty)) => {
                let name = self.types.name(ty);
                position.semantic(format!("invalid recursive type {name}"))
            }
            Err(Unusable::OnlyLists) => {
                position.unsupported("types that consist only of lists of themselves")
            }
            Err(Unusable::TooLarge) => position.unsupported("types this large"),
        }
    }

    fn interface(&mut self, elements: &[InterfaceElement]) -> Result<GoType> {
        let mut result = Interface::default();
        let mut own: Vec<&str> = Vec::new();
        for element in elements {
            match element {
                InterfaceElement::Method(name, signature) => {
                    if name.text == "_" {
                        return name
                            .position
                            .semantic("methods must have a unique non-blank name");
                    }
                    if own.contains(&&*name.text) {
                        let message = format!("duplicate method {}", name.text);
                        return name.position.semantic(message);
                    }
                    own.push(&name.text);
                    let signature = self.signature(signature)?;
                    let name = name.text.clone();
                    result.methods.push(Method { name, signature });
                }
                InterfaceElement::Embedded(ty) => {
                    let position = ty.position;
                    self.allows_constraints = true;
                    let ty = self.type_kind(ty)?;
                    if matches!(self.types.underlying(ty), GoType::Named(_)) {
                        return position.unsupported("interfaces that refer to each other");
                    }
                    let Some(other) = self.types.interface_of(ty).cloned() else {
                        self.limit(&mut result, vec![(false, ty)]);
                        continue;
                    };
                    result.methods.extend(other.methods);
                    result.is_comparable |= other.is_comparable;
                    if let Some(set) = other.set {
                        self.limit(&mut result, set);
                    }
                }
                InterfaceElement::Union(types) => {
                    let mut set = Vec::new();
                    for (is_wide, source) in types {
                        self.allows_constraints = true;
                        let ty = self.type_kind(source)?;
                        let position = source.position;
                        match self.types.interface_of(ty) {
                            Some(Interface {
                                methods,
                                set: Some(other),
                                ..
                            }) if methods.is_empty() && !is_wide => set.extend(other),
                            Some(_) => {
                                return position.unsupported("this interface as part of a union");
                            }
                            None if *is_wide && self.types.underlying(ty) != ty => {
                                let name = self.types.name(ty);
                                let message =
                                    format!("invalid use of ~ ({name} is a defined type)");
                                return position.semantic(message);
                            }
                            None => set.push((*is_wide, ty)),
                        }
                    }
                    self.limit(&mut result, set);
                }
            }
        }
        result.methods.sort_by(|a, b| a.name.cmp(&b.name));
        result.methods.dedup();
        if result
            .methods
            .windows(2)
            .any(|pair| pair[0].name == pair[1].name)
        {
            let position = match &elements[0] {
                InterfaceElement::Method(name, _) => name.position,
                InterfaceElement::Embedded(ty) => ty.position,
                InterfaceElement::Union(types) => types[0].1.position,
            };
            return position.semantic("duplicate method with another signature");
        }
        Ok(self.types.constraint_interface(result))
    }

    /// Limits an interface to types that are in another set as well.
    fn limit(&self, interface: &mut Interface, set: Vec<(bool, GoType)>) {
        let Some(known) = interface.set.take() else {
            interface.set = Some(set);
            return;
        };
        let contains = |set: &[(bool, GoType)], (is_wide, ty): (bool, GoType)| {
            set.iter().any(|&(accepts_wide, member)| {
                if accepts_wide {
                    self.types.underlying(ty) == self.types.underlying(member)
                } else {
                    !is_wide && ty == member
                }
            })
        };
        let mut both: Vec<_> = known
            .iter()
            .copied()
            .filter(|&ty| contains(&set, ty))
            .collect();
        for &ty in &set {
            if contains(&known, ty) && !both.contains(&ty) {
                both.push(ty);
            }
        }
        interface.set = Some(both);
    }

    fn structure(&mut self, fields: &[ast::Field]) -> Result<GoType> {
        let mut result: Vec<Field> = Vec::new();
        for field in fields {
            let ty = self.ty(&field.ty)?;
            if field.is_embedded {
                let target = match ty {
                    GoType::Pointer(_) => self.types.target(ty),
                    _ => None,
                };
                if self.types.target(target.unwrap_or(ty)).is_some() {
                    let message = "embedded field type cannot be a pointer";
                    return field.ty.position.semantic(message);
                }
            }
            for name in &field.names {
                if name.text != "_" && result.iter().any(|other| other.name == name.text) {
                    return name.position.semantic(format!("{} redeclared", name.text));
                }
                result.push(Field {
                    name: name.text.clone(),
                    ty,
                    is_embedded: field.is_embedded,
                    tag: field.tag.clone(),
                });
            }
        }
        Ok(self.types.structure(result))
    }

    fn declare_in_package(
        &mut self,
        name: &'a str,
        position: Position,
        entity: Entity,
    ) -> Result<()> {
        if name == "panic" {
            return position.unsupported("another meaning for `panic`");
        }
        if name != "_" && self.package.insert(name, entity).is_some() {
            return position.semantic(format!("{name} redeclared in this block"));
        }
        Ok(())
    }

    fn declare_variables(&mut self, spec: &'a ast::VariableSpec) -> Result<()> {
        let (count, values) = (spec.names.len(), spec.values.len());
        let is_shared = values == 1 && count > 1;
        if !is_shared && values > 0 {
            check_values(spec.names[0].position, count, values)?;
        }
        let mut names = Vec::new();
        let mut variables = Vec::new();
        for (index, name) in spec.names.iter().enumerate() {
            check_name(name)?;
            let is_blank = name.text == "_";
            names.push(name);
            variables.push((!is_blank).then_some(self.variables.len()));
            if !is_blank {
                let entity = Entity::PackageVariable(self.variables.len());
                self.declare_in_package(&name.text, name.position, entity)?;
                self.variables.push(PackageVariable {
                    initializer: self.initializers.len(),
                    global: None,
                });
            }
            if !is_shared || index + 1 == count {
                self.initializers.push(Initializer {
                    names: mem::take(&mut names),
                    variables: mem::take(&mut variables),
                    ty: spec.ty.as_ref(),
                    values: if is_shared {
                        &spec.values
                    } else {
                        spec.values.get(index..=index).unwrap_or_default()
                    },
                    state: InitializerState::Unknown,
                    references: BTreeSet::new(),
                });
            }
        }
        Ok(())
    }

    pub(crate) fn signature(&mut self, function: &ast::Signature) -> Result<Signature> {
        let mut types = |parameters: &[ast::Parameter]| {
            let types = parameters.iter().map(|parameter| self.ty(&parameter.ty));
            types.collect::<Result<_>>()
        };
        Ok(Signature {
            parameters: types(&function.parameters)?,
            is_variadic: function.is_variadic,
            results: types(&function.results)?,
        })
    }

    /// Returns the value of a constant of the package, and computes it if it is not known yet.
    pub(crate) fn package_constant(
        &mut self,
        index: usize,
        position: Position,
    ) -> Result<(GoType, Value)> {
        let constant = &mut self.constants[index];
        let (name, spec) = (constant.name, constant.spec);
        let value_index = constant.index;
        match mem::replace(&mut constant.state, ConstantState::InProgress) {
            ConstantState::Unknown => {}
            ConstantState::InProgress => {
                return position.semantic(format!("initialization cycle for {}", name.text));
            }
            ConstantState::Known(ty, value) => {
                constant.state = ConstantState::Known(ty, value.clone());
                return Ok((ty, value));
            }
        }
        // It does not see the names of the function that uses it.
        let frame = mem::take(&mut self.frame);
        let (ty, value) = self.constant_value(spec, value_index)?;
        self.frame = frame;
        self.constants[index].state = ConstantState::Known(ty, value.clone());
        Ok((ty, value))
    }

    /// Computes one of the constants of a declaration.
    pub(crate) fn constant_value(
        &mut self,
        spec: &ast::ConstantSpec,
        index: usize,
    ) -> Result<(GoType, Value)> {
        let iota = self.iota.replace(spec.index);
        let ty = spec.source.ty.as_ref();
        let ty = ty.map(|ty| self.ty(ty)).transpose()?;
        let mut value = self.expression(&spec.source.values[index])?;
        if let Some(ty) = ty {
            value = self.assignable(value, ty, "constant declaration")?;
        }
        self.iota = iota;
        let position = value.position;
        match value.into_constant() {
            Some(constant) => Ok(constant),
            None => position.semantic("the value of a constant is not constant"),
        }
    }

    /// Returns the type of a variable of the package and the first of its global variables.
    pub(crate) fn package_variable(
        &mut self,
        index: usize,
        position: Position,
    ) -> Result<(GoType, GlobalIndex)> {
        if let Some(global) = self.variables[index].global {
            return Ok(global);
        }
        let initializer = self.variables[index].initializer;
        match self.initializers[initializer].ty {
            // The value does not matter for the type.
            Some(ty) => {
                let frame = mem::take(&mut self.frame);
                let ty = self.nested(position, |checker| checker.ty(ty))?;
                self.frame = frame;
                Ok(self.create_globals(index, ty))
            }
            None => {
                self.nested(position, |checker| {
                    checker.initializer(initializer, position)
                })?;
                match self.variables[index].global {
                    Some(global) => Ok(global),
                    None => position.semantic("initialization cycle"),
                }
            }
        }
    }

    fn create_globals(&mut self, index: usize, ty: GoType) -> (GoType, GlobalIndex) {
        let global = GlobalIndex(self.globals.len());
        for (part, ty) in self.types.held(ty).into_iter().enumerate() {
            let initializer = &self.initializers[self.variables[index].initializer];
            let position = initializer.variables.iter().position(|&v| v == Some(index));
            let name = &initializer.names[position.unwrap_or(0)].text;
            self.globals.push(hir::Global {
                name: format!("main.{name}.{index}.{part}"),
                initial: zero_constant(ty),
            });
        }
        *self.variables[index].global.insert((ty, global))
    }

    /// Runs checks again if they find variables that need an object, so that these are known from
    /// the start.
    fn until_known(&mut self, run: impl Fn(&mut Self) -> Result<()>) -> Result<()> {
        // Something else can be checked in the meantime.
        let outer = mem::take(&mut self.new_literals);
        loop {
            let known = self.boxed.len();
            run(self)?;
            if self.boxed.len() == known {
                break;
            }
            self.forget_literals();
        }
        self.new_literals = outer;
        Ok(())
    }

    /// Creates the function that initializes variables, unless it exists.
    fn initializer(&mut self, index: usize, position: Position) -> Result<()> {
        let initializer = &mut self.initializers[index];
        match initializer.state {
            InitializerState::Unknown => initializer.state = InitializerState::InProgress,
            InitializerState::InProgress => {
                let name = &initializer.names[0].text;
                return position.semantic(format!("initialization cycle or refers to {name}"));
            }
            InitializerState::Known(_) => return Ok(()),
        }
        let function = self.new_function(Signature::default());
        let frame = mem::take(&mut self.frame);
        let references = mem::take(&mut self.references);
        let iota = self.iota.take();
        self.until_known(|checker| checker.initializer_code(index, function))?;
        self.frame = frame;
        self.iota = iota;
        let initializer = &mut self.initializers[index];
        initializer.references = mem::replace(&mut self.references, references);
        initializer.state = InitializerState::Known(FunctionIndex(function));
        Ok(())
    }

    fn initializer_code(&mut self, index: usize, function: usize) -> Result<()> {
        let initializer = &self.initializers[index];
        let (names, values) = (initializer.names.clone(), initializer.values);
        let (variables, declared) = (initializer.variables.clone(), initializer.ty);
        self.frame = Frame {
            scopes: vec![HashMap::new()],
            function,
            ..Frame::default()
        };
        let declared = declared.map(|ty| self.ty(ty)).transpose()?;
        let mut body = Vec::new();
        if let (Some(ty), []) = (declared, values) {
            for variable in variables.into_iter().flatten() {
                if self.variables[variable].global.is_none() {
                    self.create_globals(variable, ty);
                }
            }
        } else {
            let start = names[0].position;
            let values = self.initial_values(start, names.len(), declared, values)?;
            let types: Vec<GoType> = values.iter().map(|value| value.ty).collect();
            let values = self.all_parts(values, &mut body);
            for ((variable, ty), parts) in variables.into_iter().zip(types).zip(values) {
                let Some(variable) = variable else {
                    body.extend(parts.into_iter().map(hir::Statement::Expression));
                    continue;
                };
                let (_, first) = match self.variables[variable].global {
                    Some(global) => global,
                    None => self.create_globals(variable, ty),
                };
                self.store_global(first, ty, parts, &mut body);
            }
        }
        let code = hir::Function {
            name: format!("main.{}.{index}", names[0].text),
            parameter_count: 0,
            locals: mem::take(&mut self.frame.locals),
            result: None,
            is_traced: false,
            is_uninterrupted: false,
            body,
        };
        self.code[function] = Some(code);
        Ok(())
    }

    /// Creates the arrays and structures that global variables hold from the start.
    fn zero_function(&mut self) -> FunctionIndex {
        self.frame = Frame::default();
        let mut body = Vec::new();
        for index in 0..self.variables.len() {
            if let Some((ty, global)) = self.variables[index].global
                && self.types.is_compound(ty)
            {
                let parts = self.zero(ty);
                let parts = self.settle(parts, &mut body);
                let value = self.in_object(ty, parts, &mut body);
                body.push(hir::Statement::Expression(hir::Expression {
                    ty: value.ty,
                    kind: ExpressionKind::AssignGlobal(global, Box::new(value)),
                    location: None,
                }));
            }
        }
        let function = self.new_function(Signature::default());
        self.code[function] = Some(hir::Function {
            name: "main.<zero>".to_owned(),
            parameter_count: 0,
            locals: mem::take(&mut self.frame.locals),
            result: None,
            is_traced: false,
            is_uninterrupted: false,
            body,
        });
        FunctionIndex(function)
    }

    /// Returns the functions that initialize variables. The next one is always the first in the
    /// program whose variables depend on nothing that is not initialized.
    fn initialization_order(
        &self,
        functions: &HashMap<usize, BTreeSet<Reference>>,
    ) -> Result<Vec<FunctionIndex>> {
        // What each depends on, directly or through functions.
        let mut waiting: Vec<(usize, HashSet<usize>)> = Vec::new();
        for (index, initializer) in self.initializers.iter().enumerate() {
            if initializer.values.is_empty() {
                continue;
            }
            let mut dependencies = HashSet::new();
            let mut seen = HashSet::new();
            let mut open: Vec<Reference> = initializer.references.iter().copied().collect();
            while let Some(reference) = open.pop() {
                if !seen.insert(reference) {
                    continue;
                }
                match reference {
                    // Calls through interfaces do not count, since any method can be meant.
                    Reference::Function(function) => {
                        open.extend(functions.get(&function).into_iter().flatten());
                    }
                    Reference::Variable(variable) => {
                        let other = self.variables[variable].initializer;
                        if !self.initializers[other].values.is_empty() {
                            dependencies.insert(other);
                        }
                    }
                }
            }
            waiting.push((index, dependencies));
        }
        let mut order = Vec::new();
        let mut done = HashSet::new();
        while !waiting.is_empty() {
            let next = waiting
                .iter()
                .position(|(_, dependencies)| dependencies.is_subset(&done));
            let Some(next) = next else {
                let name = self.initializers[waiting[0].0].names[0];
                let message = format!("initialization cycle for {}", name.text);
                return name.position.semantic(message);
            };
            let (index, _) = waiting.remove(next);
            done.insert(index);
            if let InitializerState::Known(function) = self.initializers[index].state {
                order.push(function);
            }
        }
        Ok(order)
    }

    // Names

    pub(crate) fn lookup(&mut self, name: &str) -> Option<Entity> {
        if let Some(entity) = self.find_local(self.outer.len(), name) {
            return Some(entity);
        }
        let package = (!self.frame.is_library).then_some(&self.package);
        if let Some(entity) = package.and_then(|package| package.get(name)) {
            return Some(entity.clone());
        }
        Some(match name {
            "true" => Entity::Constant(GoType::UntypedBool, Value::Bool(true)),
            "false" => Entity::Constant(GoType::UntypedBool, Value::Bool(false)),
            "iota" => Entity::Iota,
            "nil" => Entity::Nil,
            "append" => Entity::Builtin(Builtin::Append),
            "cap" => Entity::Builtin(Builtin::Capacity),
            "copy" => Entity::Builtin(Builtin::Copy),
            "len" => Entity::Builtin(Builtin::Length),
            "make" => Entity::Builtin(Builtin::Make),
            "new" => Entity::Builtin(Builtin::New),
            "panic" => Entity::Builtin(Builtin::Panic),
            "recover" => Entity::Builtin(Builtin::Recover),
            "delete" => Entity::Builtin(Builtin::Delete),
            "clear" => Entity::Builtin(Builtin::Clear),
            "close" => Entity::Builtin(Builtin::Close),
            "comparable" => Entity::Type(self.types.constraint_interface(Interface {
                is_comparable: true,
                ..Interface::default()
            })),
            "any" => Entity::Type(self.types.any()),
            "error" => Entity::Type(self.types.error()),
            _ => match GoType::from_name(name) {
                Some(ty) => Entity::Type(ty),
                None if self.frame.is_library => {
                    let types = &self.library.types;
                    if self.is_generic_in_library(name) {
                        let generic = self.library_generic(name).ok()?;
                        match self.generics[generic].kind {
                            GenericKind::Type(..) => Entity::GenericType(generic),
                            GenericKind::Function(_) => Entity::GenericFunction(generic),
                        }
                    } else if types.iter().any(|spec| spec.name.text == name) {
                        Entity::Type(self.library_type(name).ok()?)
                    } else if self.is_in_library(name) {
                        Entity::Function(self.library_function(name).ok()?)
                    } else {
                        return None;
                    }
                }
                None => return None,
            },
        })
    }

    /// Explains why [`lookup`](Self::lookup) found nothing.
    pub(crate) fn unknown<T>(&self, name: &str, position: Position) -> Result<T> {
        if UNSUPPORTED.contains(&name) {
            return position.unsupported(format!("`{name}`"));
        }
        if name == "_" {
            return position.semantic("cannot use _ as value");
        }
        position.semantic(format!("undefined: {name}"))
    }

    pub(crate) fn ty(&mut self, ty: &ast::Type) -> Result<GoType> {
        let result = self.type_kind(ty)?;
        // Types within others that are not known yet are checked along with those.
        if self.unknown_types == 0 && !matches!(ty.kind, TypeKind::Name(_)) {
            self.check_type(ty.position, result)?;
        }
        Ok(result)
    }

    fn type_kind(&mut self, ty: &ast::Type) -> Result<GoType> {
        let allows_constraints = mem::take(&mut self.allows_constraints);
        let result = self.any_type(ty)?;
        if !allows_constraints && let Some(interface) = self.types.interface_of(result) {
            let reason = if interface.set.is_some() {
                "contains type constraints"
            } else {
                "is (or embeds) comparable"
            };
            if interface.set.is_some() || interface.is_comparable {
                let name = self.types.name(result);
                let message =
                    format!("cannot use type {name} outside a type constraint: interface {reason}");
                return ty.position.semantic(message);
            }
        }
        Ok(result)
    }

    fn any_type(&mut self, ty: &ast::Type) -> Result<GoType> {
        match &ty.kind {
            TypeKind::Map(key, value) => {
                let position = key.position;
                let key = self.type_kind(key)?;
                let value = self.type_kind(value)?;
                self.map_type(position, key, value)
            }
            TypeKind::Channel(direction, element) => {
                let element = self.type_kind(element)?;
                self.channel_type(ty.position, *direction, element)
            }
            TypeKind::Generic(name, arguments) => {
                let generic = match self.lookup(name) {
                    Some(Entity::GenericType(generic)) => generic,
                    Some(_) => {
                        return ty
                            .position
                            .semantic(format!("{name} is not a generic type"));
                    }
                    None => return self.unknown(name, ty.position),
                };
                let mut types = Vec::new();
                for argument in arguments.iter() {
                    types.push(self.type_kind(argument)?);
                }
                self.generic_type(ty.position, generic, types)
            }
            TypeKind::Pointer(target) => {
                let target = self.type_kind(target)?;
                Ok(self.types.pointer(target))
            }
            TypeKind::Function(signature) => {
                let signature = self.signature(signature)?;
                Ok(self.types.function(signature))
            }
            TypeKind::Structure(fields) => self.structure(fields),
            TypeKind::Interface(elements) => self.interface(elements),
            TypeKind::Name(name) if name.contains('.') => {
                let (package, name) = name.split_once('.').unwrap_or_default();
                self.qualified_type(ty.position, package, name)
            }
            TypeKind::Name(name) => match self.lookup(name) {
                Some(Entity::PackageType(index)) => self.package_type(index, ty.position),
                Some(Entity::Type(ty)) => Ok(ty),
                Some(Entity::GenericType(_)) => {
                    let message = format!("cannot use generic type {name} without instantiation");
                    ty.position.semantic(message)
                }
                Some(_) => ty.position.semantic(format!("{name} is not a type")),
                None => self.unknown(name, ty.position),
            },
            TypeKind::Slice(element) => {
                let element = self.type_kind(element)?;
                Ok(self.types.slice(element))
            }
            TypeKind::Array(None, _) => ty
                .position
                .semantic("invalid use of [...] array (outside a composite literal)"),
            TypeKind::Array(Some(length), element) => {
                let length = self.array_length(length)?;
                let element = self.type_kind(element)?;
                self.array_type(ty.position, element, length)
            }
        }
    }

    /// Creates an array type, unless it is too large.
    pub(crate) fn array_type(
        &mut self,
        position: Position,
        element: GoType,
        length: i64,
    ) -> Result<GoType> {
        let array = self.types.array(element, length);
        // The size of types that are not known yet is checked later.
        let size = if self.unknown_types == 0 {
            self.types.go_size(array)
        } else {
            0
        };
        if size.max(length) > 1 << 40 {
            return position.unsupported("arrays this large");
        }
        Ok(array)
    }

    pub(crate) fn declare(&mut self, name: &ast::Name, entity: Entity) -> Result<()> {
        if name.text == "_" {
            return Ok(());
        }
        if name.text == "panic" {
            return name.position.unsupported("another meaning for `panic`");
        }
        let Some(scope) = self.frame.scopes.last_mut() else {
            return Ok(());
        };
        if scope.insert(name.text.clone(), entity).is_some() {
            let message = format!("{} redeclared in this block", name.text);
            return name.position.semantic(message);
        }
        Ok(())
    }

    /// Creates a variable that the program cannot see.
    pub(crate) fn temporary(&mut self, ty: Type) -> LocalId {
        let name = String::new();
        self.frame.locals.push(hir::Local { name, ty });
        LocalId(self.frame.locals.len() - 1)
    }

    /// Creates variables for the parts of a value, and returns the first one.
    pub(crate) fn locals(&mut self, name: &str, ty: GoType) -> LocalId {
        let first = LocalId(self.frame.locals.len());
        for ty in self.types.parts(ty) {
            let name = name.to_owned();
            self.frame.locals.push(hir::Local { name, ty });
        }
        first
    }

    /// Declares a variable with a value.
    pub(crate) fn introduce(
        &mut self,
        name: &ast::Name,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Entity> {
        // Arrays are objects anyway.
        let is_boxed = name.text != "_"
            && self.boxed.contains(&name.position)
            && self.types.length(ty).is_none();
        let (local, entity) = if is_boxed {
            let parts = self.settle(parts, output);
            let object = self.in_object(ty, parts, output);
            let object_type = object.ty.unwrap_or(Type::Ptr);
            let local = LocalId(self.frame.locals.len());
            self.frame.locals.push(hir::Local {
                name: name.text.clone(),
                ty: object_type,
            });
            output.push(hir::Statement::Declare(local, Some(object)));
            (local, Entity::Boxed(local, ty))
        } else {
            let local = self.locals(&name.text, ty);
            declare_parts(local, parts, output);
            (local, Entity::Variable(local, ty))
        };
        self.frame.declared.insert(local, name.position);
        self.declare(name, entity.clone())?;
        Ok(entity)
    }

    /// Declares a variable that has to be used.
    pub(crate) fn declare_variable(
        &mut self,
        name: &ast::Name,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let entity = self.introduce(name, ty, parts, output)?;
        if let (true, Entity::Variable(local, _) | Entity::Boxed(local, _)) =
            (name.text != "_", entity)
        {
            self.frame.unused.insert(local, name.clone());
        }
        Ok(())
    }

    pub(crate) fn new_loop(&mut self) -> LoopId {
        self.frame.next_loop += 1;
        LoopId(self.frame.next_loop)
    }

    /// Runs a function that recurses, unless that has happened too often.
    pub(crate) fn nested<T>(
        &mut self,
        position: Position,
        run: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        self.depth += 1;
        if self.depth > MAXIMUM_DEPTH {
            return position.unsupported("code nested this deeply");
        }
        let result = run(self);
        self.depth -= 1;
        result
    }

    // Functions

    /// Reserves a place for a function.
    pub(crate) fn new_function(&mut self, signature: Signature) -> usize {
        self.functions.push(signature);
        self.code.push(None);
        self.functions.len() - 1
    }

    /// Returns a function that the compiler creates.
    pub(crate) fn helper(&mut self, helper: Helper) -> FunctionIndex {
        if let Some(&index) = self.helpers.get(&helper) {
            return FunctionIndex(index);
        }
        let index = self.new_function(Signature::default());
        self.helpers.insert(helper, index);
        self.pending.push((index, Pending::Helper(helper)));
        FunctionIndex(index)
    }

    /// Changes whenever the program uses something else that late functions depend on.
    fn variety(&self) -> usize {
        let callables = self.callables.values().map(BTreeMap::len);
        1 + self.types.variety() + callables.sum::<usize>()
    }

    /// Whether the library has a function.
    pub(crate) fn is_in_library(&self, name: &str) -> bool {
        let mut functions = self.library.functions.iter();
        functions.any(|function| function.receiver.is_none() && function.name.text == name)
    }

    /// Runs code that sees the names of the library.
    fn in_library<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let frame = Frame {
            is_library: true,
            ..Frame::default()
        };
        let frame = mem::replace(&mut self.frame, frame);
        let result = run(self)?;
        self.frame = frame;
        Ok(result)
    }

    /// Returns a function of the library. Those that it calls are found when it is checked.
    pub(crate) fn library_function(&mut self, name: &str) -> Result<usize> {
        let mut functions = self.library.functions.iter();
        let position = functions
            .position(|function| function.receiver.is_none() && function.name.text == name);
        let Some(position) = position else {
            return Position::LIBRARY.semantic(format!("the library has no function {name}"));
        };
        self.library_function_at(position)
    }

    fn library_function_at(&mut self, position: usize) -> Result<usize> {
        let helper = Helper::Library(position);
        if let Some(&index) = self.helpers.get(&helper) {
            return Ok(index);
        }
        let library = self.library;
        let function = &library.functions[position];
        let signature = self.in_library(|checker| checker.signature(&function.signature))?;
        if let Some(&index) = self.helpers.get(&helper) {
            return Ok(index);
        }
        let index = self.new_function(signature);
        self.helpers.insert(helper, index);
        let pending = match Intrinsic::from_name(&function.name.text) {
            Some(intrinsic) if !function.has_body => {
                let helper = Helper::Intrinsic(intrinsic);
                self.helpers.insert(helper, index);
                Pending::Helper(helper)
            }
            _ => Pending::Library(function),
        };
        self.pending.push((index, pending));
        Ok(index)
    }

    /// Returns a type of the library and declares its methods.
    pub(crate) fn library_type(&mut self, name: &str) -> Result<GoType> {
        if let Some(&known) = self.library_types.get(name) {
            return Ok(known);
        }
        let library = self.library;
        let mut types = library.types.iter();
        let Some(spec) = types.find(|spec| spec.name.text == name) else {
            return Position::LIBRARY.semantic(format!("the library has no type {name}"));
        };
        let defined = self.types.define(name, true);
        // It can refer to itself.
        self.library_types
            .insert(name.to_owned(), GoType::Named(defined));
        self.unknown_types += 1;
        let ty = self.in_library(|checker| checker.ty(&spec.ty))?;
        self.unknown_types -= 1;
        self.types.complete(defined, ty);
        let ty = self.types.defined(defined);
        self.library_types.insert(name.to_owned(), ty);
        for (position, function) in library.functions.iter().enumerate() {
            let Some(receiver) = &function.receiver else {
                continue;
            };
            let (is_pointer, base) = match &receiver.ty.kind {
                TypeKind::Pointer(target) => (true, &target.kind),
                kind => (false, kind),
            };
            if !matches!(base, TypeKind::Name(base) if base == name) {
                continue;
            }
            let index = self.library_function_at(position)?;
            let receiver = if is_pointer {
                self.types.pointer(ty)
            } else {
                ty
            };
            self.receivers.insert(index, receiver);
            self.methods
                .insert((defined, function.name.text.clone()), index);
        }
        Ok(ty)
    }

    /// Returns the global variable for a part of the results of functions.
    pub(crate) fn result_global(&mut self, part: usize, ty: Type) -> GlobalIndex {
        let globals = &mut self.globals;
        *self.results.entry((part, ty)).or_insert_with(|| {
            globals.push(hir::Global {
                name: format!("<result {part} {ty}>"),
                initial: zero_constant(ty),
            });
            GlobalIndex(globals.len() - 1)
        })
    }

    pub(crate) fn function(
        &mut self,
        index: usize,
        function: &ast::Function,
        is_library: bool,
        types: &generics::Types,
    ) -> Result<()> {
        // There can be several functions with these names.
        let name = match &*function.name.text {
            name if is_library && function.receiver.is_some() => {
                format!("<library>.{name}.{index}")
            }
            name if is_library && !types.is_empty() => format!("<library>.{name}.{index}"),
            name if is_library => format!("<library>.{name}"),
            name if !types.is_empty() => format!("main.{name}.{index}"),
            name if function.receiver.is_some() => format!("main.{name}.{index}"),
            name @ ("init" | "_") => format!("main.{name}.{index}"),
            name => format!("main.{name}"),
        };
        self.until_known(|checker| {
            checker.frame = Frame {
                is_library,
                function: index,
                types: types.iter().cloned().collect(),
                ..Frame::default()
            };
            checker.function_code(index, function, name.clone())
        })
    }

    /// Creates the code of a function in the current frame.
    pub(crate) fn function_code(
        &mut self,
        index: usize,
        function: &ast::Function,
        name: String,
    ) -> Result<()> {
        let signature = self.functions[index].clone();
        self.frame.scopes = vec![HashMap::new()];
        self.frame.results.clone_from(&signature.results);

        let mut body = Vec::new();
        let receiver = self.receivers.get(&index).copied();
        let types = receiver.into_iter().chain(signature.parameters);
        let parameters = function
            .receiver
            .iter()
            .chain(&function.signature.parameters);
        let mut boxed = Vec::new();
        for (parameter, ty) in parameters.zip(types) {
            let name = parameter.name.as_ref();
            let local = self.locals(name.map_or("_", |name| &name.text), ty);
            let Some(name) = name else {
                continue;
            };
            if self.boxed.contains(&name.position) && self.types.length(ty).is_none() {
                boxed.push((name, ty, local));
                continue;
            }
            self.frame.declared.insert(local, name.position);
            self.declare(name, Entity::Variable(local, ty))?;
        }
        let parameter_count = self.frame.locals.len();
        for (name, ty, local) in boxed {
            let parts = self.local_parts(local, ty);
            self.introduce(name, ty, parts, &mut body)?;
        }
        for (result, &ty) in function.signature.results.iter().zip(&signature.results) {
            if let Some(name) = &result.name {
                let zero = self.zero(ty);
                let entity = self.introduce(name, ty, zero, &mut body)?;
                let variable = (name.text.clone(), entity);
                self.frame.result_variables.push(variable);
            }
        }

        // Parameters belong to the same block as the statements.
        let mut start = body;
        let mut body = Vec::new();
        if function.has_defer {
            self.begin_deferring(&mut start)?;
        }
        self.statements(&function.body, &mut body)?;
        self.frame.scopes.clear();
        if !signature.results.is_empty() {
            if !crate::statements::list_terminates(&function.body) {
                return function.end.semantic("missing return");
            }
            body.push(hir::Statement::Unreachable);
        }
        // This has to happen before anything else.
        start.splice(0..0, self.begin_recovery());
        self.end_deferring(body, &mut start)?;
        let body = start;
        if let Some((_, name)) = self.frame.unused.pop_first() {
            let message = format!("declared and not used: {}", name.text);
            return name.position.semantic(message);
        }
        let labels = self.frame.labels.iter();
        let unused = labels.filter(|(_, (_, is_used))| !is_used);
        if let Some((name, (position, _))) =
            unused.min_by_key(|(_, (position, _))| (position.line, position.column))
        {
            return position.semantic(format!("label {name} defined and not used"));
        }

        let result = signature.results.first();
        self.code[index] = Some(hir::Function {
            name,
            parameter_count,
            locals: mem::take(&mut self.frame.locals),
            result: result.map(|&result| self.types.parts(result)[0]),
            is_traced: false,
            // Goroutines share what the library changes, such as maps.
            is_uninterrupted: self.frame.is_library,
            body,
        });
        Ok(())
    }
}

/// Begins the lifetime of the variables for the parts of a value.
pub(crate) fn declare_parts(
    first: LocalId,
    parts: Vec<hir::Expression>,
    output: &mut Vec<hir::Statement>,
) {
    for (index, part) in parts.into_iter().enumerate() {
        let local = LocalId(first.0 + index);
        output.push(hir::Statement::Declare(local, Some(part)));
    }
}

fn check_name(name: &ast::Name) -> Result<()> {
    if matches!(&*name.text, "init" | "main") {
        let message = format!("cannot declare {} - must be func", name.text);
        return name.position.semantic(message);
    }
    Ok(())
}

pub(crate) fn check_values(position: Position, targets: usize, values: usize) -> Result<()> {
    if targets == values {
        return Ok(());
    }
    let message = format!("assignment mismatch: {targets} on the left but {values} on the right");
    position.semantic(message)
}

/// Checks that a declaration of constants has one value for each name.
pub(crate) fn check_count(spec: &ast::ConstantSpec) -> Result<()> {
    let (names, values) = (spec.names.len(), spec.source.values.len());
    if names == values {
        return Ok(());
    }
    let what = if names > values { "missing" } else { "extra" };
    let position = spec.names[0].position;
    position.semantic(format!("{what} value in a declaration of constants"))
}

pub(crate) fn location(position: Position) -> SourceLocation {
    SourceLocation {
        file: SourceFileId::from_raw(position.is_library.into()),
        line: position.line,
        column: position.column,
    }
}

/// Creates a constant expression without a place in the source code.
pub(crate) fn constant(constant: Constant) -> hir::Expression {
    hir::Expression {
        ty: Some(constant.ty()),
        kind: ExpressionKind::Constant(constant),
        location: None,
    }
}
