//! Checks the rules of the language and produces HIR.
//!
//! Besides types, this covers the rules on reachability and on variables being
//! assigned before use. The latter is slightly stricter than Java in that
//! assignments within `&&`, `||` and `?:` count only if they always happen.

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir as hir;
use neon_hir::{FunctionIndex, GlobalIndex, LocalId};
use neon_nir::{Constant, FloatPredicate, IntPredicate, SourceFileId, SourceLocation, Type};

use crate::ast::{self, BinaryOp, Expression, ExpressionKind, Literal, Method, UnaryOp};
use crate::classes::{Callee, ClassIndex, Classes};
use crate::error::{JavaError, Position};
use crate::fold::{constant_value, fold, integer_value};
use crate::statements::{Expected, JumpTarget, State, merge};
use crate::types::JavaType;
use crate::{lexer, parser};

pub(crate) type Result<T> = std::result::Result<T, JavaError>;

const DIVISION_BY_ZERO: &str =
    "Exception in thread \"main\" java.lang.ArithmeticException: / by zero";

const TEXT_IS_UNSUPPORTED: &str = "text other than directly in `System.out.print` and `println`";

/// The part of the Java library that NeonMulti provides.
const LIBRARY: &str = include_str!("../library/lang.java");

/// Shown as the source file of library code.
const LIBRARY_PATH: &str = "<neon>/java/lang.java";

/// Checks a source file.
pub(crate) fn check(path: &str, program: &[ast::Class]) -> Result<hir::Program> {
    let library = parser::parse_library(lexer::tokenize(LIBRARY)?)?;
    let classes = Classes::new(program, &library)?;

    let mut functions = Vec::new();
    let mut main = None;
    let indices = || (0..classes.list.len()).map(ClassIndex);
    for index in indices().take(program.len()) {
        for method in &classes.list[index.0].source.methods {
            if method.is_main() && main.is_none() {
                main = Some((index, FunctionIndex(functions.len())));
            }
            functions.push(MethodChecker::new(&classes, index).method(method)?);
        }
    }
    let mut globals = classes.globals.clone();
    for index in indices() {
        let initializer = MethodChecker::new(&classes, index).initializer(&mut globals)?;
        functions.extend(initializer);
    }
    // Compiling a library method can request others.
    let mut next = 0;
    loop {
        let request = match classes.requests.borrow().get(next) {
            Some(request) => (request.class, request.method),
            None => break,
        };
        functions.push(MethodChecker::new(&classes, request.0).method(request.1)?);
        next += 1;
    }

    let mut source_files = vec![path.to_owned()];
    if next > 0 {
        source_files.push(LIBRARY_PATH.to_owned());
    }
    let mut entry = Vec::new();
    if let Some((class, main)) = main {
        entry.extend(classes.list[class.0].initializer);
        entry.push(main);
    }
    Ok(hir::Program {
        name: program
            .first()
            .map_or_else(|| "empty".to_owned(), |class| class.name.clone()),
        source_files,
        globals,
        functions,
        entry,
    })
}

struct Local {
    ty: JavaType,
    is_final: bool,
    /// The value of a final variable that Java treats as a constant.
    constant: Option<Constant>,
}

/// Part of the text that a print statement writes.
enum Piece {
    Text(String),
    Value(JavaType, hir::Expression),
}

/// What a name without a class refers to.
#[derive(Clone, Copy)]
pub(crate) enum Name {
    Local(LocalId),
    /// The array parameter of `main`.
    Arguments,
    /// A variable whose initial value is being checked.
    BeingDeclared,
}

/// A variable that an expression refers to.
#[derive(Clone, Copy)]
enum Variable {
    Local(LocalId),
    Field(ClassIndex, usize),
}

pub(crate) struct MethodChecker<'c, 'a> {
    classes: &'c Classes<'a>,
    class: ClassIndex,
    /// While initializing a field, its position. Later ones cannot be read yet.
    field: Option<usize>,
    pub(crate) result: Option<JavaType>,
    locals: Vec<Local>,
    pub(crate) hir_locals: Vec<hir::Local>,
    /// The visible local names.
    pub(crate) scope: Vec<(&'a str, Name)>,
    pub(crate) state: State,
    pub(crate) targets: Vec<JumpTarget<'a>>,
    pub(crate) target_count: usize,
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    pub(crate) fn new(classes: &'c Classes<'a>, class: ClassIndex) -> Self {
        Self {
            classes,
            class,
            field: None,
            result: None,
            locals: Vec::new(),
            hir_locals: Vec::new(),
            scope: Vec::new(),
            state: Some(Vec::new()),
            targets: Vec::new(),
            target_count: 0,
        }
    }

    fn location(&self, position: Position) -> Option<SourceLocation> {
        // The program is the first source file, and the library the second.
        let file = u32::from(self.classes.list[self.class.0].is_library);
        Some(SourceLocation {
            file: SourceFileId::from_raw(file),
            line: position.line,
            column: position.column,
        })
    }

    /// Evaluates the initial value of a field, if it is a constant expression.
    pub(crate) fn constant(mut self, value: &'a Expression, ty: JavaType) -> Option<Constant> {
        constant_value(&self.assigned_expression(value, ty).ok()?)
    }

    /// Checks the initial values of all fields. Returns a function that computes
    /// them unless they are all constant, and adds the variable that keeps it from
    /// running twice.
    fn initializer(mut self, globals: &mut Vec<hir::Global>) -> Result<Option<hir::Function>> {
        let class = &self.classes.list[self.class.0];
        let mut body = Vec::new();
        for (index, field) in class.fields.iter().enumerate() {
            self.field = Some(index);
            if let Some(value) = &field.source.value {
                let value = self.assigned_expression(value, field.source.ty)?;
                if let Some(global) = field.global {
                    let kind = hir::ExpressionKind::AssignGlobal(global, Box::new(value));
                    body.push(hir::Statement::Expression(expression(
                        field.source.ty.nir(),
                        kind,
                    )));
                }
            }
        }
        if class.initializer.is_none() {
            return Ok(None);
        }
        let name = format!("{}.<clinit>()", class.source.name);
        let started = GlobalIndex(globals.len());
        globals.push(hir::Global {
            name: format!("{name} started"),
            initial: Constant::Bool(false),
        });
        // Set first, so that code called from here can use the class.
        let start =
            hir::ExpressionKind::AssignGlobal(started, Box::new(constant(Constant::Bool(true))));
        body.insert(0, hir::Statement::Expression(expression(Type::Bool, start)));
        Ok(Some(hir::Function {
            name,
            parameter_count: 0,
            locals: self.hir_locals,
            result: None,
            body: vec![hir::Statement::If {
                condition: expression(Type::Bool, hir::ExpressionKind::Global(started)),
                then_body: Vec::new(),
                else_body: body,
            }],
        }))
    }

    fn method(mut self, method: &'a Method) -> Result<hir::Function> {
        self.result = method.result;
        let mut types = Vec::new();
        for parameter in &method.parameters {
            if let Some(ty) = parameter.ty {
                let local =
                    self.declare(&parameter.name, parameter.position, ty, parameter.is_final)?;
                self.assign(local);
                types.push(ty.to_string());
            } else {
                self.scope.push((&parameter.name, Name::Arguments));
                types.push("String[]".to_owned());
            }
        }
        let parameter_count = self.locals.len();
        let body = match &method.body {
            Some(body) => self.block(body)?,
            None => Vec::new(),
        };
        if self.state.is_some() && method.result.is_some() {
            return method.position.semantic(format!(
                "method `{}` does not return a value on every path",
                method.name
            ));
        }
        Ok(hir::Function {
            name: format!(
                "{}.{}({})",
                self.classes.list[self.class.0].source.name,
                method.name,
                types.join(", ")
            ),
            parameter_count,
            locals: self.hir_locals,
            result: method.result.map(JavaType::nir),
            body,
        })
    }

    // Variables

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
        if self.scope.iter().any(|(other, _)| *other == name) {
            return position.semantic(format!("variable `{name}` is already defined"));
        }
        Ok(())
    }

    pub(crate) fn new_local(&mut self, name: &str, ty: JavaType, is_final: bool) -> LocalId {
        let id = LocalId(self.locals.len());
        self.locals.push(Local {
            ty,
            is_final,
            constant: None,
        });
        self.hir_locals.push(hir::Local {
            name: name.to_owned(),
            ty: ty.nir(),
        });
        id
    }

    pub(crate) fn set_type(&mut self, local: LocalId, ty: JavaType) {
        self.locals[local.0].ty = ty;
        self.hir_locals[local.0].ty = ty.nir();
    }

    pub(crate) fn set_constant(&mut self, local: LocalId, value: Option<Constant>) {
        self.locals[local.0].constant = value;
    }

    pub(crate) fn assign(&mut self, local: LocalId) {
        if let Some(assigned) = &mut self.state {
            if assigned.len() <= local.0 {
                assigned.resize(local.0 + 1, false);
            }
            assigned[local.0] = true;
        }
    }

    fn find(&self, path: &[String], position: Position) -> Result<Variable> {
        let local = |name: &str| self.scope.iter().rev().find(|(other, _)| *other == name);
        match path {
            [name] => match local(name) {
                Some((_, Name::Local(local))) => Ok(Variable::Local(*local)),
                Some((_, Name::Arguments)) => {
                    position.unsupported(format!("program arguments (`{name}`)"))
                }
                Some((_, Name::BeingDeclared)) => {
                    position.unsupported("variables used in their own initial value")
                }
                None => match self.find_field(self.class, name) {
                    Some(field) => Ok(Variable::Field(self.class, field)),
                    None => position.semantic(format!("variable `{name}` is not defined")),
                },
            },
            [class, name] if local(class).is_none() => {
                let Some(index) = self.classes.find(class, self.class) else {
                    return position.unsupported(format!("the field `{class}.{name}`"));
                };
                let info = &self.classes.list[index.0];
                match self.find_field(index, name) {
                    Some(field) if info.fields[field].source.is_private && index != self.class => {
                        position.semantic(format!("field `{class}.{name}` is private"))
                    }
                    Some(field) => Ok(Variable::Field(index, field)),
                    None if info.is_library => {
                        position.unsupported(format!("the field `{class}.{name}`"))
                    }
                    None => position.semantic(format!("class `{class}` has no field `{name}`")),
                }
            }
            _ => position.unsupported(format!("the field `{}`", path.join("."))),
        }
    }

    fn find_field(&self, class: ClassIndex, name: &str) -> Option<usize> {
        let fields = &self.classes.list[class.0].fields;
        fields.iter().position(|field| field.source.name == name)
    }

    /// Finds a variable that must have a value.
    /// Checks that a variable has a value and returns an expression for it, which
    /// expects its class to be initialized.
    fn read(
        &self,
        variable: Variable,
        path: &[String],
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        match variable {
            Variable::Local(local) => {
                let is_assigned = |state: &Vec<bool>| state.get(local.0).copied().unwrap_or(false);
                if self.state.as_ref().is_some_and(|state| !is_assigned(state)) {
                    let name = path.join(".");
                    return position
                        .semantic(format!("variable `{name}` might not have been assigned"));
                }
                Ok(self.local(local))
            }
            Variable::Field(class, index) => {
                let is_early = self.field.is_some_and(|current| index >= current);
                if is_early && path.len() == 1 {
                    return position.semantic(format!(
                        "field `{}` is used before it is initialized",
                        path.join(".")
                    ));
                }
                let field = &self.classes.list[class.0].fields[index];
                let ty = field.source.ty;
                Ok(match (field.constant, field.global) {
                    (None, Some(global)) => (
                        ty,
                        expression(ty.nir(), hir::ExpressionKind::Global(global)),
                    ),
                    (Some(value), _) => (ty, constant(value)),
                    // Only seen while looking for constants, which ignores errors.
                    (None, None) => return position.semantic("this field is not constant"),
                })
            }
        }
    }

    /// Finds a variable that must be assignable.
    /// Finds a variable that must be assignable, with its type.
    fn write(&self, path: &[String], position: Position) -> Result<(Variable, JavaType)> {
        let variable = self.find(path, position)?;
        let (is_final, ty) = match variable {
            Variable::Local(local) => {
                let local = &self.locals[local.0];
                (local.is_final, local.ty)
            }
            Variable::Field(class, index) => {
                let field = self.classes.list[class.0].fields[index].source;
                (field.is_final, field.ty)
            }
        };
        if is_final {
            let name = path.join(".");
            return position.semantic(format!("cannot assign the final variable `{name}`"));
        }
        Ok((variable, ty))
    }

    /// Creates an expression that assigns a variable. It produces the new value,
    /// or the previous one if `is_exchange`.
    fn store(
        &mut self,
        variable: Variable,
        ty: JavaType,
        value: hir::Expression,
        is_exchange: bool,
    ) -> hir::Expression {
        let value = Box::new(value);
        let kind = match variable {
            Variable::Local(local) => {
                self.assign(local);
                if is_exchange {
                    hir::ExpressionKind::Exchange(local, value)
                } else {
                    hir::ExpressionKind::Assign(local, value)
                }
            }
            Variable::Field(class, index) => {
                match self.classes.list[class.0].fields[index].global {
                    Some(global) if is_exchange => {
                        hir::ExpressionKind::ExchangeGlobal(global, value)
                    }
                    Some(global) => hir::ExpressionKind::AssignGlobal(global, value),
                    // Only constants have no variable, and they are final.
                    None => return *value,
                }
            }
        };
        expression(ty.nir(), kind)
    }

    /// Returns a call that initializes a class, if using it from here might be
    /// what triggers that.
    fn initialization(&self, class: ClassIndex) -> Option<hir::Statement> {
        let initializer = self.classes.list[class.0].initializer?;
        (class != self.class).then(|| {
            hir::Statement::Expression(hir::Expression {
                ty: None,
                kind: hir::ExpressionKind::Call(initializer, Vec::new()),
                location: None,
            })
        })
    }

    /// Makes sure that the class of a variable is initialized before `value` is
    /// evaluated.
    fn initialized(&self, variable: Variable, value: hir::Expression) -> hir::Expression {
        let initialization = match variable {
            // Constants are used without their class.
            Variable::Field(class, index)
                if self.classes.list[class.0].fields[index].constant.is_none() =>
            {
                self.initialization(class)
            }
            _ => None,
        };
        sequence(initialization.into_iter().collect(), value)
    }

    /// Evaluates a value into a new variable, for use after other statements.
    fn hold(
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

    // Printing

    pub(crate) fn is_standard_output(&self, qualifier: &[String]) -> bool {
        qualifier == ["System", "out"] && !self.classes.is_redefined("System")
    }

    pub(crate) fn print(
        &mut self,
        position: Position,
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<Vec<hir::Statement>> {
        let ends_line = match name {
            "println" => true,
            "print" => false,
            _ => return position.unsupported(format!("`System.out.{name}`")),
        };
        let mut pieces = Vec::new();
        match arguments {
            [] if ends_line => {}
            [argument] if matches!(argument.kind, ExpressionKind::Switch(_)) => {
                let (ty, value) = self.argument(argument)?;
                pieces.push(Piece::Value(ty, value));
            }
            [argument] => self.pieces(argument, &mut pieces)?,
            _ => {
                return position.semantic(format!("`{name}` does not take these arguments"));
            }
        }

        let mut statements = Vec::new();
        let mut calls = Vec::new();
        let is_joined = pieces.len() > 1;
        for piece in pieces {
            match piece {
                Piece::Text(text) if text.is_empty() => {}
                Piece::Text(text) => {
                    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
                    let arguments = vec![
                        expression(Type::Ptr, hir::ExpressionKind::Data(text.into_bytes())),
                        constant(Constant::I64(length)),
                    ];
                    calls.push(runtime_statement(&runtime::PRINT_TEXT, arguments));
                }
                Piece::Value(ty, mut value) => {
                    // Joined text is complete before any of it is printed, so all
                    // values are computed first.
                    if is_joined {
                        value = self.hold(ty, value, &mut statements);
                    }
                    calls.push(print_value(ty, value));
                }
            }
        }
        statements.append(&mut calls);
        if ends_line {
            statements.push(runtime_statement(&runtime::PRINT_LINE, Vec::new()));
        }
        Ok(statements)
    }

    /// Splits the argument of a print statement at the `+` that join text.
    fn pieces(&mut self, argument: &'a Expression, pieces: &mut Vec<Piece>) -> Result<()> {
        match &argument.kind {
            ExpressionKind::Literal(Literal::Text(text)) => pieces.push(Piece::Text(text.clone())),
            ExpressionKind::Binary(BinaryOp::Add, lhs, rhs) if is_text(argument) => {
                self.pieces(lhs, pieces)?;
                self.pieces(rhs, pieces)?;
            }
            _ => {
                let (ty, value) = self.expression(argument)?;
                pieces.push(Piece::Value(ty, value));
            }
        }
        Ok(())
    }

    // Expressions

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
                    Literal::Text(_) => return position.unsupported(TEXT_IS_UNSUPPORTED),
                };
                (ty, constant(value))
            }
            ExpressionKind::Name(path) => {
                let variable = self.find(path, position)?;
                let (ty, value) = self.read(variable, path, position)?;
                (ty, self.initialized(variable, value))
            }
            ExpressionKind::Switch(switch) => self.switch_expression(position, switch, None)?,
            ExpressionKind::Call {
                qualifier,
                name,
                arguments,
            } => match self.call(position, qualifier, name, arguments)? {
                (Some(ty), call) => (ty, call),
                (None, _) => return position.semantic(format!("`{name}` does not return a value")),
            },
            ExpressionKind::Unary(op, operand) => {
                let (ty, operand) = self.expression(operand)?;
                unary(position, *op, ty, operand)?
            }
            ExpressionKind::Binary(op @ (BinaryOp::And | BinaryOp::Or), lhs, rhs) => {
                let lhs = Box::new(self.condition(lhs)?);
                let after = self.state.clone();
                let rhs = Box::new(self.condition(rhs)?);
                self.state = after;
                let kind = match op {
                    BinaryOp::And => hir::ExpressionKind::And(lhs, rhs),
                    _ => hir::ExpressionKind::Or(lhs, rhs),
                };
                (JavaType::Boolean, fold(expression(Type::Bool, kind)))
            }
            ExpressionKind::Binary(op, lhs, rhs) => {
                let lhs = self.expression(lhs)?;
                let rhs = self.expression(rhs)?;
                binary(position, *op, lhs, rhs)?
            }
            ExpressionKind::Assign {
                target,
                op: None,
                value,
            } => {
                let (variable, ty) = self.write(target, position)?;
                let mut value = self.assigned_expression(value, ty)?;
                // The class is initialized after the value is evaluated.
                let mut before = Vec::new();
                if let Variable::Field(class, _) = variable
                    && let Some(initialization) = self.initialization(class)
                {
                    value = self.hold(ty, value, &mut before);
                    before.push(initialization);
                }
                (ty, sequence(before, self.store(variable, ty, value, false)))
            }
            ExpressionKind::Assign {
                target,
                op: Some(op),
                value,
            } => {
                let (variable, ty) = self.write(target, position)?;
                let previous = self.read(variable, target, position)?;
                let value = self.expression(value)?;
                let (result, mut value) = binary(position, *op, previous, value)?;
                value.location = self.location(position);
                let value = convert(value, result, ty);
                let stored = self.store(variable, ty, value, false);
                (ty, self.initialized(variable, stored))
            }
            ExpressionKind::Step {
                target,
                is_increment,
                is_prefix,
            } => {
                let (variable, ty) = self.write(target, position)?;
                let previous = self.read(variable, target, position)?;
                if !ty.is_numeric() {
                    return position.semantic("`++` and `--` need a numeric variable");
                }
                let op = if *is_increment {
                    BinaryOp::Add
                } else {
                    BinaryOp::Subtract
                };
                let one = (JavaType::Int, constant(Constant::I32(1)));
                let (result, next) = binary(position, op, previous, one)?;
                let next = convert(next, result, ty);
                let stored = self.store(variable, ty, next, !is_prefix);
                (ty, self.initialized(variable, stored))
            }
            ExpressionKind::Cast(ty, operand) => {
                if let ExpressionKind::Switch(switch) = &operand.kind {
                    // The cast applies to each result.
                    let expected = Some(Expected::Cast(*ty));
                    return self.switch_expression(operand.position, switch, expected);
                }
                let (from, operand) = self.expression(operand)?;
                (*ty, cast(operand, from, *ty, position)?)
            }
            ExpressionKind::Conditional(condition, then_value, else_value) => {
                let condition = self.condition(condition)?;
                let before = self.state.clone();
                let (then_type, then_value) = self.expression(then_value)?;
                let after_then = std::mem::replace(&mut self.state, before);
                let (else_type, else_value) = self.expression(else_value)?;
                self.state = merge(after_then, self.state.take());
                let Some(ty) = conditional_type(
                    (then_type, integer_value(&then_value)),
                    (else_type, integer_value(&else_value)),
                ) else {
                    return position
                        .unsupported(format!("`?:` between {then_type} and {else_type}"));
                };
                let kind = hir::ExpressionKind::Conditional(
                    Box::new(condition),
                    Box::new(convert(then_value, then_type, ty)),
                    Box::new(convert(else_value, else_type, ty)),
                );
                (ty, fold(expression(ty.nir(), kind)))
            }
        };
        checked.location = self.location(position);
        Ok((ty, checked))
    }

    fn local(&self, local: LocalId) -> (JavaType, hir::Expression) {
        let Local { ty, constant, .. } = self.locals[local.0];
        let kind = constant.map_or(
            hir::ExpressionKind::Local(local),
            hir::ExpressionKind::Constant,
        );
        (ty, expression(ty.nir(), kind))
    }

    /// Checks a call. The type is `None` if the method returns nothing.
    pub(crate) fn call(
        &mut self,
        position: Position,
        qualifier: &[String],
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let classes = self.classes;
        if self.is_standard_output(qualifier) {
            return position.semantic(format!("`System.out.{name}` does not return a value"));
        }
        let index = match qualifier {
            [] => Some(self.class),
            [class] => classes.find(class, self.class),
            _ => None,
        };
        let qualified = qualifier.iter().map(String::as_str).chain([name]);
        let qualified = qualified.collect::<Vec<_>>().join(".");
        let Some(index) = index else {
            return position.unsupported(format!("the method `{qualified}`"));
        };
        let class = &classes.list[index.0];
        let class_name = &class.source.name;
        let Some(overloads) = class.methods.get(name) else {
            return if class.is_library {
                position.unsupported(format!("the method `{qualified}`"))
            } else {
                position.semantic(format!("class `{class_name}` has no method `{name}`"))
            };
        };

        let mut types = Vec::new();
        let mut values = Vec::new();
        for argument in arguments {
            let (ty, value) = self.argument(argument)?;
            types.push(ty);
            values.push(value);
        }
        let widens = |from: &[JavaType], to: &[JavaType]| {
            from.len() == to.len() && from.iter().zip(to).all(|(from, to)| from.widens_to(*to))
        };
        let applicable: Vec<_> = overloads
            .iter()
            .filter(|method| !method.is_private || index == self.class)
            .filter(|method| widens(&types, &method.parameters))
            .collect();
        // The most specific method could pass its arguments on to all others.
        let method = applicable.iter().find(|method| {
            applicable
                .iter()
                .all(|other| widens(&method.parameters, &other.parameters))
        });
        let Some(method) = method else {
            let types: Vec<String> = types.iter().map(ToString::to_string).collect();
            let call = format!("{name}({})", types.join(", "));
            return position.semantic(if applicable.is_empty() {
                format!("class `{class_name}` has no accessible method that matches `{call}`")
            } else {
                format!("the call `{call}` is ambiguous")
            });
        };
        let mut arguments: Vec<hir::Expression> = values
            .into_iter()
            .zip(types.iter().zip(&method.parameters))
            .map(|(value, (&from, &to))| convert(value, from, to))
            .collect();
        // The class is initialized after the arguments are evaluated.
        let mut before = Vec::new();
        if let Some(initialization) = self.initialization(index) {
            arguments = arguments
                .into_iter()
                .zip(&method.parameters)
                .map(|(value, &ty)| self.hold(ty, value, &mut before))
                .collect();
            before.push(initialization);
        }
        let kind = match classes.callee(index, method) {
            Callee::Function(function) => hir::ExpressionKind::Call(function, arguments),
            Callee::Runtime(function) => hir::ExpressionKind::RuntimeCall(function, arguments),
        };
        let call = hir::Expression {
            ty: method.result.map(JavaType::nir),
            kind,
            location: self.location(position),
        };
        Ok((method.result, sequence(before, call)))
    }

    /// Checks a value that is assigned to a variable of type `ty`, or used in the
    /// same way.
    pub(crate) fn assigned_expression(
        &mut self,
        source: &'a Expression,
        ty: JavaType,
    ) -> Result<hir::Expression> {
        if let ExpressionKind::Switch(switch) = &source.kind {
            let expected = Some(Expected::Assignment(ty));
            let (_, value) = self.switch_expression(source.position, switch, expected)?;
            return Ok(value);
        }
        let (from, value) = self.expression(source)?;
        assignable(value, from, ty, source.position)
    }

    /// Checks an argument of a call. Java would convert each result of a switch to
    /// the type of the parameter, which is only known once an overload is chosen.
    fn argument(&mut self, source: &'a Expression) -> Result<(JavaType, hir::Expression)> {
        if let ExpressionKind::Switch(switch) = &source.kind {
            return self.switch_argument(source.position, switch);
        }
        self.expression(source)
    }
}

pub(crate) fn expression(ty: Type, kind: hir::ExpressionKind) -> hir::Expression {
    hir::Expression {
        ty: Some(ty),
        kind,
        location: None,
    }
}

fn constant(value: Constant) -> hir::Expression {
    expression(value.ty(), hir::ExpressionKind::Constant(value))
}

/// Whether an expression is text, which `+` joins to other operands.
fn is_text(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Literal(Literal::Text(_)) => true,
        ExpressionKind::Binary(BinaryOp::Add, lhs, rhs) => is_text(lhs) || is_text(rhs),
        _ => false,
    }
}

/// Converts between types that are the same or both numeric.
pub(crate) fn convert(value: hir::Expression, from: JavaType, to: JavaType) -> hir::Expression {
    from.conversion_to(to)
        .into_iter()
        .fold(value, |value, (op, ty)| {
            let location = value.location;
            let kind = hir::ExpressionKind::Convert(op, Box::new(value));
            fold(hir::Expression {
                ty: Some(ty),
                kind,
                location,
            })
        })
}

/// Converts a value as a cast does.
pub(crate) fn cast(
    value: hir::Expression,
    from: JavaType,
    to: JavaType,
    position: Position,
) -> Result<hir::Expression> {
    if from != to && !(from.is_numeric() && to.is_numeric()) {
        return position.semantic(format!("cannot convert {from} to {to}"));
    }
    Ok(convert(value, from, to))
}

/// Converts a value as an assignment does: by widening, or by narrowing a
/// constant that fits.
pub(crate) fn assignable(
    value: hir::Expression,
    from: JavaType,
    to: JavaType,
    position: Position,
) -> Result<hir::Expression> {
    if from.widens_to(to) || narrows((from, integer_value(&value)), to) {
        Ok(convert(value, from, to))
    } else {
        position.semantic(format!("cannot convert {from} to {to} implicitly"))
    }
}

/// Whether a constant of a type up to `int` fits into a smaller type.
pub(crate) fn narrows((from, value): (JavaType, Option<i64>), to: JavaType) -> bool {
    let Some(value) = value else {
        return false;
    };
    let value = if from == JavaType::Char {
        value & 0xffff
    } else {
        value
    };
    from.is_integral()
        && from != JavaType::Long
        && to
            .small_range()
            .is_some_and(|(low, high)| (low..=high).contains(&value))
}

/// The type of `?:`, given the types of both results and their constant values.
fn conditional_type(
    left: (JavaType, Option<i64>),
    right: (JavaType, Option<i64>),
) -> Option<JavaType> {
    if left.0 == right.0 {
        return Some(left.0);
    }
    if !left.0.is_numeric() || !right.0.is_numeric() {
        return None;
    }
    let mut kinds = [left.0, right.0];
    kinds.sort_by_key(|&ty| ty != JavaType::Byte);
    if kinds == [JavaType::Byte, JavaType::Short] {
        return Some(JavaType::Short);
    }
    for (constant, other) in [(left, right), (right, left)] {
        if constant.0 == JavaType::Int && narrows(constant, other.0) {
            return Some(other.0);
        }
    }
    Some(left.0.promoted_with(right.0))
}

fn unary(
    position: Position,
    op: UnaryOp,
    ty: JavaType,
    operand: hir::Expression,
) -> Result<(JavaType, hir::Expression)> {
    let is_valid = match op {
        UnaryOp::Not => ty == JavaType::Boolean,
        UnaryOp::Complement => ty.is_integral(),
        UnaryOp::Plus | UnaryOp::Minus => ty.is_numeric(),
    };
    if !is_valid {
        return position.semantic(format!("this operator does not apply to {ty}"));
    }
    let promoted = ty.promoted();
    let operand = convert(operand, ty, promoted);
    let integer = |value: i8| match promoted {
        JavaType::Long => constant(Constant::I64(value.into())),
        _ => constant(Constant::I32(value.into())),
    };
    let kind = match op {
        UnaryOp::Plus => return Ok((promoted, operand)),
        UnaryOp::Not => hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Xor,
            Box::new(operand),
            Box::new(constant(Constant::Bool(true))),
        ),
        UnaryOp::Complement => hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Xor,
            Box::new(operand),
            Box::new(integer(-1)),
        ),
        UnaryOp::Minus if promoted.is_floating() => {
            hir::ExpressionKind::FloatNegate(Box::new(operand))
        }
        UnaryOp::Minus => hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Sub,
            Box::new(integer(0)),
            Box::new(operand),
        ),
    };
    Ok((promoted, fold(expression(promoted.nir(), kind))))
}

/// Checks any binary operator except `&&` and `||`.
fn binary(
    position: Position,
    op: BinaryOp,
    (left, lhs): (JavaType, hir::Expression),
    (right, rhs): (JavaType, hir::Expression),
) -> Result<(JavaType, hir::Expression)> {
    use neon_nir::BinaryOp as Nir;

    let is_shift = matches!(
        op,
        BinaryOp::ShiftLeft | BinaryOp::ShiftRight | BinaryOp::ShiftRightUnsigned
    );
    let is_bitwise = matches!(op, BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor);
    let is_equality = matches!(op, BinaryOp::Equal | BinaryOp::NotEqual);
    let is_boolean = left == JavaType::Boolean && right == JavaType::Boolean;
    let is_valid = match (left.is_numeric(), right.is_numeric()) {
        (true, true) => !(is_shift || is_bitwise) || (left.is_integral() && right.is_integral()),
        _ => is_boolean && (is_bitwise || is_equality),
    };
    if !is_valid {
        return position.semantic(format!(
            "this operator does not apply to {left} and {right}"
        ));
    }

    // Shifts take their type from the left operand alone. Only the low bits of the
    // distance count, so converting it to that type is harmless.
    let ty = if is_boolean {
        JavaType::Boolean
    } else if is_shift {
        left.promoted()
    } else {
        left.promoted_with(right)
    };
    let lhs = Box::new(convert(lhs, left, ty));
    let rhs = Box::new(convert(rhs, right, ty));

    let comparison = match op {
        BinaryOp::Equal => Some((IntPredicate::Eq, FloatPredicate::Eq)),
        BinaryOp::NotEqual => Some((IntPredicate::Ne, FloatPredicate::Ne)),
        BinaryOp::Less => Some((IntPredicate::Slt, FloatPredicate::Lt)),
        BinaryOp::LessEqual => Some((IntPredicate::Sle, FloatPredicate::Le)),
        BinaryOp::Greater => Some((IntPredicate::Sgt, FloatPredicate::Gt)),
        BinaryOp::GreaterEqual => Some((IntPredicate::Sge, FloatPredicate::Ge)),
        _ => None,
    };
    if let Some((int, float)) = comparison {
        let kind = if ty.is_floating() {
            hir::ExpressionKind::CompareFloat(float, lhs, rhs)
        } else {
            hir::ExpressionKind::CompareInt(int, lhs, rhs)
        };
        return Ok((JavaType::Boolean, fold(expression(Type::Bool, kind))));
    }

    let (int, float) = match op {
        BinaryOp::Add => (Nir::Add, Nir::FAdd),
        BinaryOp::Subtract => (Nir::Sub, Nir::FSub),
        BinaryOp::Multiply => (Nir::Mul, Nir::FMul),
        BinaryOp::Divide => (Nir::SDiv, Nir::FDiv),
        BinaryOp::Remainder => (Nir::SRem, Nir::FRem),
        BinaryOp::ShiftLeft => (Nir::Shl, Nir::Shl),
        BinaryOp::ShiftRight => (Nir::AShr, Nir::AShr),
        BinaryOp::ShiftRightUnsigned => (Nir::LShr, Nir::LShr),
        BinaryOp::BitAnd => (Nir::And, Nir::And),
        BinaryOp::BitOr => (Nir::Or, Nir::Or),
        _ => (Nir::Xor, Nir::Xor),
    };
    let kind = if ty.is_floating() {
        hir::ExpressionKind::Binary(float, lhs, rhs)
    } else if matches!(op, BinaryOp::Divide | BinaryOp::Remainder) {
        hir::ExpressionKind::CheckedDivide {
            op: int,
            lhs,
            rhs,
            message: DIVISION_BY_ZERO,
        }
    } else {
        hir::ExpressionKind::Binary(int, lhs, rhs)
    };
    Ok((ty, fold(expression(ty.nir(), kind))))
}

/// Runs statements before evaluating an expression.
fn sequence(statements: Vec<hir::Statement>, value: hir::Expression) -> hir::Expression {
    if statements.is_empty() {
        return value;
    }
    hir::Expression {
        ty: value.ty,
        location: value.location,
        kind: hir::ExpressionKind::Sequence(statements, Box::new(value)),
    }
}

fn runtime_statement(
    function: &'static RuntimeFunction,
    arguments: Vec<hir::Expression>,
) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: hir::ExpressionKind::RuntimeCall(function, arguments),
        location: None,
    })
}

/// Prints a value the way Java converts it to text.
fn print_value(ty: JavaType, value: hir::Expression) -> hir::Statement {
    let (function, value) = match ty {
        JavaType::Boolean => {
            let op = neon_nir::ConvertOp::ZExt;
            let kind = hir::ExpressionKind::Convert(op, Box::new(value));
            (&runtime::PRINT_BOOL, expression(Type::I32, kind))
        }
        JavaType::Char => (&runtime::PRINT_UTF16, convert(value, ty, JavaType::Int)),
        JavaType::Float => (&runtime::JAVA_PRINT_F32, value),
        JavaType::Double => (&runtime::JAVA_PRINT_F64, value),
        JavaType::Byte | JavaType::Short | JavaType::Int | JavaType::Long => {
            (&runtime::PRINT_I64, convert(value, ty, JavaType::Long))
        }
    };
    runtime_statement(function, vec![value])
}
