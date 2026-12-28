//! Checks the declarations of a program and what names mean.

use std::collections::{BTreeMap, HashMap};
use std::mem;

use neon_hir as hir;
use neon_hir::{FunctionIndex, LocalId, LoopId};
use neon_nir::{SourceFileId, SourceLocation};

use crate::ast;
use crate::error::{GoError, Position};
use crate::statements::Target;
use crate::types::{GoType, Value};

pub(crate) type Result<T> = std::result::Result<T, GoError>;

/// How deeply expressions may nest, along with the constants that they lead to.
const MAXIMUM_DEPTH: usize = 400;

/// Names that Go declares but that mean something not supported yet.
const UNSUPPORTED: &[&str] = &[
    "any",
    "append",
    "cap",
    "clear",
    "close",
    "comparable",
    "complex",
    "complex128",
    "complex64",
    "copy",
    "delete",
    "error",
    "imag",
    "make",
    "max",
    "min",
    "new",
    "nil",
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
    Variable(LocalId, GoType),
    /// A function, by its position in [`Checker::functions`].
    Function(usize),
    /// The package `fmt`, by the position of its import.
    Format(usize),
    /// The function `len`.
    Length,
}

/// The parameters and the result of a function.
pub(crate) struct Signature {
    pub(crate) parameters: Vec<GoType>,
    pub(crate) result: Option<GoType>,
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

pub(crate) struct Checker<'a> {
    package: HashMap<&'a str, Entity>,
    constants: Vec<PackageConstant<'a>>,
    pub(crate) functions: Vec<Signature>,
    /// Whether each import was used.
    pub(crate) used_imports: Vec<bool>,
    pub(crate) iota: Option<usize>,
    depth: usize,

    // The function being checked
    /// Names declared in it, innermost block last.
    pub(crate) scopes: Vec<HashMap<String, Entity>>,
    pub(crate) locals: Vec<hir::Local>,
    /// Variables that nothing has used so far.
    pub(crate) unused: BTreeMap<LocalId, ast::Name>,
    pub(crate) result: Option<GoType>,
    /// The result, if it has a name.
    pub(crate) result_variable: Option<(String, LocalId)>,
    /// The loops and switches around the current statement.
    pub(crate) targets: Vec<Target>,
    pub(crate) next_loop: usize,
    /// The labels seen so far, and whether they were used.
    pub(crate) labels: HashMap<String, (Position, bool)>,
}

/// Checks a program and turns it into HIR.
pub(crate) fn check(path: &str, file: &ast::File) -> Result<hir::Program> {
    let mut checker = Checker {
        package: HashMap::new(),
        constants: Vec::new(),
        functions: Vec::new(),
        used_imports: vec![false; file.imports.len()],
        iota: None,
        depth: 0,
        scopes: Vec::new(),
        locals: Vec::new(),
        unused: BTreeMap::new(),
        result: None,
        result_variable: None,
        targets: Vec::new(),
        next_loop: 0,
        labels: HashMap::new(),
    };
    checker.declare_package(file)?;
    for index in 0..checker.constants.len() {
        let position = checker.constants[index].name.position;
        checker.package_constant(index, position)?;
    }

    let mut functions = Vec::new();
    let mut initializers = Vec::new();
    let mut main = None;
    for (index, function) in file.functions.iter().enumerate() {
        match &*function.name.text {
            "init" => initializers.push(FunctionIndex(index)),
            "main" => main = Some(FunctionIndex(index)),
            _ => {}
        }
        functions.push(checker.function(index, function)?);
    }
    for (import, is_used) in file.imports.iter().zip(&checker.used_imports) {
        if !is_used && import.name.as_ref().is_none_or(|name| name.text != "_") {
            let message = format!("{:?} imported and not used", import.path);
            return import.position.semantic(message);
        }
    }
    let Some(main) = main else {
        let start = Position { line: 1, column: 1 };
        return start.semantic("function main is undeclared in the main package");
    };
    initializers.push(main);
    Ok(hir::Program {
        name: "main".to_owned(),
        source_files: vec![path.to_owned()],
        functions,
        heap_types: Vec::new(),
        globals: Vec::new(),
        entry: initializers,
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
                if matches!(&*name.text, "init" | "main") {
                    let message = format!("cannot declare {} - must be func", name.text);
                    return name.position.semantic(message);
                }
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
        for (index, function) in file.functions.iter().enumerate() {
            let name = &*function.name.text;
            if matches!(name, "init" | "main")
                && !(function.parameters.is_empty() && function.result.is_none())
            {
                let message = format!("func {name} must have no arguments and no return values");
                return function.name.position.semantic(message);
            }
            if name != "init" {
                let entity = Entity::Function(index);
                self.declare_in_package(name, function.name.position, entity)?;
            }
        }
        // Types can only be found once all names are known.
        for function in &file.functions {
            let parameters = function.parameters.iter();
            let parameters = parameters.map(|parameter| self.variable_type(&parameter.ty));
            let parameters = parameters.collect::<Result<_>>()?;
            let result = function.result.as_ref();
            let result = result.map(|result| self.variable_type(&result.ty));
            let result = result.transpose()?;
            self.functions.push(Signature { parameters, result });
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
        let scopes = mem::take(&mut self.scopes);
        let (ty, value) = self.constant_value(spec, value_index)?;
        self.scopes = scopes;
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
        let ty = ty.map(|ty| self.named_type(ty)).transpose()?;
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

    // Names

    pub(crate) fn lookup(&self, name: &str) -> Option<Entity> {
        let mut scopes = self.scopes.iter().rev();
        let entity = scopes
            .find_map(|scope| scope.get(name))
            .or_else(|| self.package.get(name));
        if let Some(entity) = entity {
            return Some(entity.clone());
        }
        Some(match name {
            "true" => Entity::Constant(GoType::Bool, Value::Bool(true)),
            "false" => Entity::Constant(GoType::Bool, Value::Bool(false)),
            "iota" => Entity::Iota,
            "len" => Entity::Length,
            _ => Entity::Type(GoType::from_name(name)?),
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

    pub(crate) fn named_type(&self, name: &ast::Name) -> Result<GoType> {
        match self.lookup(&name.text) {
            Some(Entity::Type(ty)) => Ok(ty),
            Some(_) => name
                .position
                .semantic(format!("{} is not a type", name.text)),
            None => self.unknown(&name.text, name.position),
        }
    }

    /// Finds a type for a variable, parameter or result.
    pub(crate) fn variable_type(&self, name: &ast::Name) -> Result<GoType> {
        let ty = self.named_type(name)?;
        check_variable_type(ty, name.position)?;
        Ok(ty)
    }

    pub(crate) fn declare(&mut self, name: &ast::Name, entity: Entity) -> Result<()> {
        if name.text == "_" {
            return Ok(());
        }
        let Some(scope) = self.scopes.last_mut() else {
            return Ok(());
        };
        if scope.insert(name.text.clone(), entity).is_some() {
            let message = format!("{} redeclared in this block", name.text);
            return name.position.semantic(message);
        }
        Ok(())
    }

    /// Creates a variable that the program cannot see.
    pub(crate) fn temporary(&mut self, ty: neon_nir::Type) -> LocalId {
        self.local("", ty)
    }

    fn local(&mut self, name: &str, ty: neon_nir::Type) -> LocalId {
        let name = name.to_owned();
        self.locals.push(hir::Local { name, ty });
        LocalId(self.locals.len() - 1)
    }

    /// Declares a variable that has to be used.
    pub(crate) fn declare_variable(&mut self, name: &ast::Name, ty: GoType) -> Result<LocalId> {
        let local = self.local(&name.text, ty.nir());
        self.declare(name, Entity::Variable(local, ty))?;
        if name.text != "_" {
            self.unused.insert(local, name.clone());
        }
        Ok(local)
    }

    pub(crate) fn new_loop(&mut self) -> LoopId {
        self.next_loop += 1;
        LoopId(self.next_loop)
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

    fn function(&mut self, index: usize, function: &ast::Function) -> Result<hir::Function> {
        self.locals.clear();
        self.labels.clear();
        self.result_variable = None;
        self.result = self.functions[index].result;
        self.scopes = vec![HashMap::new()];

        let mut body = Vec::new();
        let parameters = function.parameters.iter().enumerate();
        for (position, parameter) in parameters {
            let ty = self.functions[index].parameters[position];
            let name = parameter.name.as_ref();
            let local = self.local(name.map_or("_", |name| &name.text), ty.nir());
            if let Some(name) = name {
                self.declare(name, Entity::Variable(local, ty))?;
            }
        }
        if let (Some(ty), Some(name)) = (
            self.result,
            function
                .result
                .as_ref()
                .and_then(|result| result.name.as_ref()),
        ) {
            let local = self.local(&name.text, ty.nir());
            self.declare(name, Entity::Variable(local, ty))?;
            self.result_variable = Some((name.text.clone(), local));
            body.push(hir::Statement::Declare(local, None));
        }

        // Parameters belong to the same block as the statements.
        self.statements(&function.body, &mut body)?;
        self.scopes.clear();
        if self.result.is_some() {
            if !crate::statements::list_terminates(&function.body) {
                return function.end.semantic("missing return");
            }
            body.push(hir::Statement::Unreachable);
        }
        if let Some((_, name)) = self.unused.pop_first() {
            let message = format!("declared and not used: {}", name.text);
            return name.position.semantic(message);
        }
        let labels = self.labels.iter();
        let unused = labels.filter(|(_, (_, is_used))| !is_used);
        if let Some((name, (position, _))) =
            unused.min_by_key(|(_, (position, _))| (position.line, position.column))
        {
            return position.semantic(format!("label {name} defined and not used"));
        }

        // There can be several functions with these names.
        let name = match &*function.name.text {
            name @ ("init" | "_") => format!("main.{name}.{index}"),
            name => format!("main.{name}"),
        };
        Ok(hir::Function {
            name,
            parameter_count: function.parameters.len(),
            locals: mem::take(&mut self.locals),
            result: self.result.map(GoType::nir),
            is_traced: false,
            body,
        })
    }
}

/// Reports a type that variables cannot have yet.
pub(crate) fn check_variable_type(ty: GoType, position: Position) -> Result<()> {
    if ty == GoType::String {
        return position.unsupported("strings that are not constant");
    }
    Ok(())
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
        file: SourceFileId::from_raw(0),
        line: position.line,
        column: position.column,
    }
}
