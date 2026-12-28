//! Checks the declarations of a program and what names mean.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;

use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex, GlobalIndex, LocalId, LoopId};
use neon_nir::{Constant, SourceFileId, SourceLocation, Type};

use crate::ast::{self, TypeKind};
use crate::error::{GoError, Position};
use crate::helpers::Helper;
use crate::lists::zero_constant;
use crate::statements::Target;
use crate::types::{GoType, Types, Value};
use crate::{lexer, parser};

pub(crate) type Result<T> = std::result::Result<T, GoError>;

/// How deeply expressions may nest, along with the declarations that they lead to.
const MAXIMUM_DEPTH: usize = 400;

/// Functions written in Go that are added to programs which need them.
const LIBRARY: &str = include_str!("../library/text.go");

/// Names that Go declares but that mean something not supported yet.
const UNSUPPORTED: &[&str] = &[
    "any",
    "clear",
    "close",
    "comparable",
    "complex",
    "complex128",
    "complex64",
    "delete",
    "error",
    "imag",
    "max",
    "min",
    "new",
    "panic",
    "print",
    "println",
    "real",
    "recover",
];

/// What a name stands for.
#[derive(Debug, Clone)]
pub(crate) enum Entity {
    Type(GoType),
    Constant(GoType, Value),
    /// A constant of the package, by its position in [`Checker::constants`].
    PackageConstant(usize),
    Iota,
    Nil,
    /// The first of the variables in HIR that hold the parts of the value.
    Variable(LocalId, GoType),
    /// A variable of the package, by its position in [`Checker::variables`].
    PackageVariable(usize),
    /// A function, by its position in [`Checker::functions`].
    Function(usize),
    /// The package `fmt`, by the position of its import.
    Format(usize),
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
}

/// The parameters and results of a function.
#[derive(Debug, Clone, Default)]
pub(crate) struct Signature {
    pub(crate) parameters: Vec<GoType>,
    /// Whether the last parameter, a slice, takes any number of arguments.
    pub(crate) is_variadic: bool,
    pub(crate) results: Vec<GoType>,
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
enum Pending<'a> {
    Library(&'a ast::Function),
    Helper(Helper),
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
    /// The results, if they have names.
    pub(crate) result_variables: Vec<(String, LocalId)>,
    /// The loops and switches around the current statement.
    pub(crate) targets: Vec<Target>,
    next_loop: usize,
    /// The labels seen so far, and whether they were used.
    pub(crate) labels: HashMap<String, (Position, bool)>,
    /// Whether it belongs to the library, which does not see the names of the program.
    is_library: bool,
}

pub(crate) struct Checker<'a> {
    pub(crate) types: Types,
    package: HashMap<&'a str, Entity>,
    constants: Vec<PackageConstant<'a>>,
    variables: Vec<PackageVariable>,
    initializers: Vec<Initializer<'a>>,
    globals: Vec<hir::Global>,
    /// Global variables for all results of a function but the first part, by the position
    /// among the parts and the type. The caller reads them right after a call.
    results: HashMap<(usize, Type), GlobalIndex>,
    pub(crate) functions: Vec<Signature>,
    /// The code of each function, once it exists.
    code: Vec<Option<hir::Function>>,
    library: &'a ast::File,
    helpers: HashMap<Helper, usize>,
    pending: Vec<(usize, Pending<'a>)>,
    /// Whether each import was used.
    pub(crate) used_imports: Vec<bool>,
    pub(crate) iota: Option<usize>,
    /// What the current declaration of the package refers to.
    pub(crate) references: BTreeSet<Reference>,
    depth: usize,
    pub(crate) frame: Frame,
}

/// Checks a program and turns it into HIR.
pub(crate) fn check(path: &str, file: &ast::File) -> Result<hir::Program> {
    let library = parser::parse(lexer::tokenize(LIBRARY, true)?)?;
    let mut checker = Checker {
        types: Types::default(),
        package: HashMap::new(),
        constants: Vec::new(),
        variables: Vec::new(),
        initializers: Vec::new(),
        globals: Vec::new(),
        results: HashMap::new(),
        functions: Vec::new(),
        code: Vec::new(),
        library: &library,
        helpers: HashMap::new(),
        pending: Vec::new(),
        used_imports: vec![false; file.imports.len()],
        iota: None,
        references: BTreeSet::new(),
        depth: 0,
        frame: Frame::default(),
    };
    checker.declare_package(file)?;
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
    let mut references = Vec::new();
    for (index, function) in file.functions.iter().enumerate() {
        match &*function.name.text {
            "init" => functions.push(FunctionIndex(index)),
            "main" => main = Some(FunctionIndex(index)),
            _ => {}
        }
        checker.references.clear();
        checker.function(index, function, false)?;
        references.push(mem::take(&mut checker.references));
    }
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
    while let Some((index, pending)) = checker.pending.pop() {
        match pending {
            Pending::Library(function) => checker.function(index, function, true)?,
            Pending::Helper(helper) => {
                checker.frame = Frame::default();
                let code = checker.helper_code(helper);
                checker.code[index] = Some(code);
            }
        }
    }
    Ok(hir::Program {
        name: "main".to_owned(),
        source_files: vec![path.to_owned(), "library/text.go".to_owned()],
        functions: checker.code.into_iter().flatten().collect(),
        heap_types: checker.types.heap_types,
        globals: checker.globals,
        entry,
        exception_type: None,
        call_stack: None,
        threads: None,
    })
}

impl<'a> Checker<'a> {
    // Declarations of the package

    fn declare_package(&mut self, file: &'a ast::File) -> Result<()> {
        for (index, import) in file.imports.iter().enumerate() {
            if import.path != "fmt" {
                let feature = format!("the package {:?}", import.path);
                return import.position.unsupported(feature);
            }
            let name = import.name.as_ref().map_or("fmt", |name| &name.text);
            self.declare_in_package(name, import.position, Entity::Format(index))?;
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
            if matches!(name, "init" | "main")
                && !(function.parameters.is_empty() && function.results.is_empty())
            {
                let message = format!("func {name} must have no arguments and no return values");
                return function.name.position.semantic(message);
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
        for (index, function) in file.functions.iter().enumerate() {
            self.functions[index] = self.signature(function)?;
        }
        Ok(())
    }

    fn declare_in_package(
        &mut self,
        name: &'a str,
        position: Position,
        entity: Entity,
    ) -> Result<()> {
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

    fn signature(&mut self, function: &ast::Function) -> Result<Signature> {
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
        for (part, ty) in self.types.parts(ty).into_iter().enumerate() {
            let initializer = &self.initializers[self.variables[index].initializer];
            let position = initializer.variables.iter().position(|&v| v == Some(index));
            let name = &initializer.names[position.unwrap_or(0)].text;
            self.globals.push(hir::Global {
                name: format!("main.{name}.{part}"),
                initial: zero_constant(ty),
            });
        }
        *self.variables[index].global.insert((ty, global))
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
        let (names, values) = (initializer.names.clone(), initializer.values);
        let (variables, declared) = (initializer.variables.clone(), initializer.ty);
        let new_frame = Frame {
            scopes: vec![HashMap::new()],
            ..Frame::default()
        };
        let frame = mem::replace(&mut self.frame, new_frame);
        let references = mem::take(&mut self.references);
        let iota = self.iota.take();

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
            body,
        };
        let function = self.new_function(Signature::default());
        self.code[function] = Some(code);
        self.frame = frame;
        self.iota = iota;
        let initializer = &mut self.initializers[index];
        initializer.references = mem::replace(&mut self.references, references);
        initializer.state = InitializerState::Known(FunctionIndex(function));
        Ok(())
    }

    /// Creates the arrays that global variables hold from the start.
    fn zero_function(&mut self) -> FunctionIndex {
        self.frame = Frame::default();
        let mut body = Vec::new();
        for index in 0..self.variables.len() {
            if let Some((ty @ GoType::Array(_), global)) = self.variables[index].global {
                for value in self.zero(ty) {
                    let kind = ExpressionKind::AssignGlobal(global, Box::new(value));
                    let ty = None;
                    let location = None;
                    body.push(hir::Statement::Expression(hir::Expression {
                        ty,
                        kind,
                        location,
                    }));
                }
            }
        }
        let function = self.new_function(Signature::default());
        self.code[function] = Some(hir::Function {
            name: "main.<zero>".to_owned(),
            parameter_count: 0,
            locals: Vec::new(),
            result: None,
            is_traced: false,
            body,
        });
        FunctionIndex(function)
    }

    /// Returns the functions that initialize variables. The next one is always the first in the
    /// program whose variables depend on nothing that is not initialized.
    fn initialization_order(
        &self,
        functions: &[BTreeSet<Reference>],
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
                    Reference::Function(function) => open.extend(&functions[function]),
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

    pub(crate) fn lookup(&self, name: &str) -> Option<Entity> {
        let mut scopes = self.frame.scopes.iter().rev();
        let package = (!self.frame.is_library).then_some(&self.package);
        let entity = scopes
            .find_map(|scope| scope.get(name))
            .or_else(|| package?.get(name));
        if let Some(entity) = entity {
            return Some(entity.clone());
        }
        Some(match name {
            "true" => Entity::Constant(GoType::Bool, Value::Bool(true)),
            "false" => Entity::Constant(GoType::Bool, Value::Bool(false)),
            "iota" => Entity::Iota,
            "nil" => Entity::Nil,
            "append" => Entity::Builtin(Builtin::Append),
            "cap" => Entity::Builtin(Builtin::Capacity),
            "copy" => Entity::Builtin(Builtin::Copy),
            "len" => Entity::Builtin(Builtin::Length),
            "make" => Entity::Builtin(Builtin::Make),
            _ => match GoType::from_name(name) {
                Some(ty) => Entity::Type(ty),
                None if self.frame.is_library => Entity::Function(self.functions_of_library(name)?),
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
        match &ty.kind {
            TypeKind::Name(name) => match self.lookup(name) {
                Some(Entity::Type(ty)) => Ok(ty),
                Some(_) => ty.position.semantic(format!("{name} is not a type")),
                None => self.unknown(name, ty.position),
            },
            TypeKind::Slice(element) => {
                let element = self.ty(element)?;
                Ok(self.types.slice(element))
            }
            TypeKind::Array(None, _) => ty
                .position
                .semantic("invalid use of [...] array (outside a composite literal)"),
            TypeKind::Array(Some(length), element) => {
                let length = self.array_length(length)?;
                let element = self.ty(element)?;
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
        if self.types.go_size(array).max(length) > 1 << 40 {
            return position.unsupported("arrays this large");
        }
        Ok(array)
    }

    pub(crate) fn declare(&mut self, name: &ast::Name, entity: Entity) -> Result<()> {
        if name.text == "_" {
            return Ok(());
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

    /// Declares a variable that has to be used.
    pub(crate) fn declare_variable(&mut self, name: &ast::Name, ty: GoType) -> Result<LocalId> {
        let local = self.locals(&name.text, ty);
        self.declare(name, Entity::Variable(local, ty))?;
        if name.text != "_" {
            self.frame.unused.insert(local, name.clone());
        }
        Ok(local)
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
    fn new_function(&mut self, signature: Signature) -> usize {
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

    /// Returns a function of the library that was asked for before.
    fn functions_of_library(&self, name: &str) -> Option<usize> {
        let position = self.library.functions.iter();
        let mut position = position.map(|function| &*function.name.text);
        let position = position.position(|function| function == name)?;
        self.helpers.get(&Helper::Library(position)).copied()
    }

    /// Returns a function of the library. Those that it calls are found on the way.
    pub(crate) fn library_function(&mut self, name: &str) -> Result<usize> {
        let library = self.library;
        let mut result = 0;
        // They are few and call each other, so all of them are declared at once.
        for (position, function) in library.functions.iter().enumerate() {
            let helper = Helper::Library(position);
            let index = match self.helpers.get(&helper) {
                Some(&index) => index,
                None => {
                    let is_library = true;
                    let frame = Frame {
                        is_library,
                        ..Frame::default()
                    };
                    let frame = mem::replace(&mut self.frame, frame);
                    let signature = self.signature(function)?;
                    self.frame = frame;
                    let index = self.new_function(signature);
                    self.helpers.insert(helper, index);
                    self.pending.push((index, Pending::Library(function)));
                    index
                }
            };
            if function.name.text == name {
                result = index;
            }
        }
        Ok(result)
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

    fn function(&mut self, index: usize, function: &ast::Function, is_library: bool) -> Result<()> {
        let signature = self.functions[index].clone();
        self.frame = Frame {
            scopes: vec![HashMap::new()],
            results: signature.results.clone(),
            is_library,
            ..Frame::default()
        };

        let mut body = Vec::new();
        for (parameter, &ty) in function.parameters.iter().zip(&signature.parameters) {
            let name = parameter.name.as_ref();
            let local = self.locals(name.map_or("_", |name| &name.text), ty);
            if let Some(name) = name {
                self.declare(name, Entity::Variable(local, ty))?;
            }
        }
        let parameter_count = self.frame.locals.len();
        for (result, &ty) in function.results.iter().zip(&signature.results) {
            if let Some(name) = &result.name {
                let local = self.locals(&name.text, ty);
                self.declare(name, Entity::Variable(local, ty))?;
                let variable = (name.text.clone(), local);
                self.frame.result_variables.push(variable);
                let zero = self.zero(ty);
                declare_parts(local, zero, &mut body);
            }
        }

        // Parameters belong to the same block as the statements.
        self.statements(&function.body, &mut body)?;
        self.frame.scopes.clear();
        if !signature.results.is_empty() {
            if !crate::statements::list_terminates(&function.body) {
                return function.end.semantic("missing return");
            }
            body.push(hir::Statement::Unreachable);
        }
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

        // There can be several functions with these names.
        let name = match &*function.name.text {
            name if is_library => format!("<library>.{name}"),
            name @ ("init" | "_") => format!("main.{name}.{index}"),
            name => format!("main.{name}"),
        };
        let result = signature.results.first();
        self.code[index] = Some(hir::Function {
            name,
            parameter_count,
            locals: mem::take(&mut self.frame.locals),
            result: result.map(|&result| self.types.parts(result)[0]),
            is_traced: false,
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
