//! Checks the rules of the language and produces HIR.
//!
//! Besides types, this covers the rules on reachability and on variables being
//! assigned before use. The latter is slightly stricter than Java in that
//! assignments within `&&`, `||` and `?:` count only if they always happen.

use std::collections::HashMap;

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{FunctionIndex, LocalId, LoopId};
use neon_nir::{Constant, FloatPredicate, IntPredicate, SourceFileId, SourceLocation, Type};

use crate::ast::{
    BinaryOp, Class, Expression, ExpressionKind, Literal, Loop, Method, Statement, StatementKind,
    UnaryOp,
};
use crate::error::{JavaError, Position};
use crate::fold::{constant_value, fold, integer_value};
use crate::types::JavaType;

type Result<T> = std::result::Result<T, JavaError>;

const DIVISION_BY_ZERO: &str =
    "Exception in thread \"main\" java.lang.ArithmeticException: / by zero";

const TEXT_IS_UNSUPPORTED: &str = "text other than directly in `System.out.print` and `println`";

/// A method that calls can refer to.
struct Signature {
    index: FunctionIndex,
    parameters: Vec<JavaType>,
    result: Option<JavaType>,
    is_private: bool,
}

/// Overloads by class name and method name.
type Methods<'a> = HashMap<&'a str, HashMap<&'a str, Vec<Signature>>>;

/// Checks a source file.
pub(crate) fn check(path: &str, classes: &[Class]) -> Result<hir::Program> {
    let mut methods = Methods::new();
    let mut entry = None;
    let mut count = 0;
    for class in classes {
        if methods.contains_key(&*class.name) {
            return class
                .position
                .semantic(format!("class `{}` is already defined", class.name));
        }
        let mut overloads: HashMap<&str, Vec<Signature>> = HashMap::new();
        for method in &class.methods {
            let index = FunctionIndex(count);
            count += 1;
            if is_main(method) {
                entry = entry.or(Some(index));
                continue;
            }
            let mut parameters = Vec::new();
            for parameter in &method.parameters {
                match parameter.ty {
                    Some(ty) => parameters.push(ty),
                    None => {
                        return parameter.position.unsupported(
                            "`String[]` parameters other than that of `public static void main`",
                        );
                    }
                }
            }
            let overloads = overloads.entry(&method.name).or_default();
            if overloads.iter().any(|other| other.parameters == parameters) {
                return method.position.semantic(format!(
                    "method `{}` is already defined with the same parameter types",
                    method.name
                ));
            }
            overloads.push(Signature {
                index,
                parameters,
                result: method.result,
                is_private: method.is_private,
            });
        }
        methods.insert(&class.name, overloads);
    }

    let mut functions = Vec::new();
    for class in classes {
        for method in &class.methods {
            functions.push(MethodChecker::new(&methods, class).method(method)?);
        }
    }
    Ok(hir::Program {
        name: classes
            .first()
            .map_or_else(|| "empty".to_owned(), |class| class.name.clone()),
        source_files: vec![path.to_owned()],
        functions,
        entry,
    })
}

/// Whether the program can start with this method.
fn is_main(method: &Method) -> bool {
    method.name == "main"
        && method.is_public
        && method.result.is_none()
        && matches!(&method.parameters[..], [parameter] if parameter.ty.is_none())
}

struct Local {
    ty: JavaType,
    is_final: bool,
    /// The value of a final variable that Java treats as a constant.
    constant: Option<Constant>,
}

/// Which variables are certainly assigned, by identifier, or `None` where control
/// cannot reach.
type State = Option<Vec<bool>>;

/// Combines the states of two paths that meet.
fn merge(left: State, right: State) -> State {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.iter().zip(&right).map(|(&l, &r)| l && r).collect()),
        (state, None) | (None, state) => state,
    }
}

/// A loop around the current statement.
struct LoopContext<'a> {
    id: LoopId,
    labels: &'a [String],
    at_break: State,
    at_continue: State,
}

/// Part of the text that a print statement writes.
enum Piece {
    Text(String),
    Value(JavaType, hir::Expression),
}

struct MethodChecker<'a> {
    methods: &'a Methods<'a>,
    class: &'a Class,
    result: Option<JavaType>,
    locals: Vec<Local>,
    hir_locals: Vec<hir::Local>,
    /// The visible names. The array parameter of `main` has no variable.
    scope: Vec<(&'a str, Option<LocalId>)>,
    state: State,
    loops: Vec<LoopContext<'a>>,
    loop_count: usize,
}

impl<'a> MethodChecker<'a> {
    fn new(methods: &'a Methods<'a>, class: &'a Class) -> Self {
        Self {
            methods,
            class,
            result: None,
            locals: Vec::new(),
            hir_locals: Vec::new(),
            scope: Vec::new(),
            state: Some(Vec::new()),
            loops: Vec::new(),
            loop_count: 0,
        }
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
                self.scope.push((&parameter.name, None));
                types.push("String[]".to_owned());
            }
        }
        let parameter_count = self.locals.len();
        let body = self.block(&method.body)?;
        if self.state.is_some() && method.result.is_some() {
            return method.position.semantic(format!(
                "method `{}` does not return a value on every path",
                method.name
            ));
        }
        Ok(hir::Function {
            name: format!("{}.{}({})", self.class.name, method.name, types.join(", ")),
            parameter_count,
            locals: self.hir_locals,
            result: method.result.map(JavaType::nir),
            body,
        })
    }

    // Variables

    fn declare(
        &mut self,
        name: &'a str,
        position: Position,
        ty: JavaType,
        is_final: bool,
    ) -> Result<LocalId> {
        self.require_new(name, position)?;
        let id = self.new_local(name, ty, is_final);
        self.scope.push((name, Some(id)));
        Ok(id)
    }

    fn require_new(&self, name: &str, position: Position) -> Result<()> {
        if self.scope.iter().any(|(other, _)| *other == name) {
            return position.semantic(format!("variable `{name}` is already defined"));
        }
        Ok(())
    }

    fn new_local(&mut self, name: &str, ty: JavaType, is_final: bool) -> LocalId {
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
        if let Some(assigned) = &mut self.state {
            assigned.resize(self.locals.len(), false);
        }
        id
    }

    fn assign(&mut self, local: LocalId) {
        if let Some(assigned) = &mut self.state {
            assigned[local.0] = true;
        }
    }

    fn find(&self, name: &str, position: Position) -> Result<LocalId> {
        match self.scope.iter().rev().find(|(other, _)| *other == name) {
            Some((_, Some(local))) => Ok(*local),
            Some((_, None)) => position.unsupported(format!("program arguments (`{name}`)")),
            None => position.semantic(format!("variable `{name}` is not defined")),
        }
    }

    /// Finds a variable that must have a value.
    fn read(&self, name: &str, position: Position) -> Result<LocalId> {
        let local = self.find(name, position)?;
        if self
            .state
            .as_ref()
            .is_some_and(|assigned| !assigned[local.0])
        {
            return position.semantic(format!("variable `{name}` might not have been assigned"));
        }
        Ok(local)
    }

    /// Finds a variable that must be assignable.
    fn write(&self, name: &str, position: Position) -> Result<LocalId> {
        let local = self.find(name, position)?;
        if self.locals[local.0].is_final {
            return position.semantic(format!("cannot assign the final variable `{name}`"));
        }
        Ok(local)
    }

    /// The state to use for code that cannot be reached but may be written.
    fn all_assigned(&self) -> State {
        Some(vec![true; self.locals.len()])
    }

    // Statements

    fn block(&mut self, statements: &'a [Statement]) -> Result<Vec<hir::Statement>> {
        let outer = self.scope.len();
        let mut checked = Vec::new();
        for statement in statements {
            checked.extend(self.statement(statement)?);
        }
        self.scope.truncate(outer);
        Ok(checked)
    }

    fn statement(&mut self, statement: &'a Statement) -> Result<Vec<hir::Statement>> {
        let position = statement.position;
        if self.state.is_none() {
            return position.semantic("unreachable statement");
        }
        Ok(match &statement.kind {
            StatementKind::Empty => Vec::new(),
            StatementKind::Declare {
                ty,
                is_final,
                variables,
            } => {
                let mut declarations = Vec::new();
                for variable in variables {
                    let position = variable.position;
                    self.require_new(&variable.name, position)?;
                    let Some(value) = &variable.value else {
                        let Some(ty) = *ty else {
                            return position.semantic("`var` needs an initial value");
                        };
                        if *is_final {
                            return position
                                .unsupported("final variables without an initial value");
                        }
                        let local = self.declare(&variable.name, position, ty, false)?;
                        declarations.push(hir::Statement::Declare(local, None));
                        continue;
                    };
                    // Java already sees the variable in its own initial value,
                    // where it can be assigned but not read.
                    if mentions(value, &variable.name) {
                        return position.unsupported("variables used in their own initial value");
                    }
                    let (value_type, checked) = self.expression(value)?;
                    let ty = ty.unwrap_or(value_type);
                    let checked = assignable(checked, value_type, ty, value.position)?;
                    let local = self.declare(&variable.name, position, ty, *is_final)?;
                    self.assign(local);
                    if *is_final {
                        self.locals[local.0].constant = constant_value(&checked);
                    }
                    declarations.push(hir::Statement::Declare(local, Some(checked)));
                }
                declarations
            }
            StatementKind::Expression(expression) => self.expression_statement(expression)?,
            StatementKind::Block(statements) => {
                vec![hir::Statement::Block(self.block(statements)?)]
            }
            StatementKind::If {
                condition,
                then_body,
                else_body,
            } => {
                let condition = self.condition(condition)?;
                let before = self.state.clone();
                let then_body = self.body(then_body)?;
                let after_then = std::mem::replace(&mut self.state, before);
                let else_body = match else_body {
                    Some(body) => self.body(body)?,
                    None => Vec::new(),
                };
                self.state = merge(after_then, self.state.take());
                vec![hir::Statement::If {
                    condition,
                    then_body,
                    else_body,
                }]
            }
            StatementKind::Loop(statement) => {
                let outer = self.scope.len();
                let checked = self.loop_statement(statement)?;
                self.scope.truncate(outer);
                vec![hir::Statement::Block(checked)]
            }
            StatementKind::Break(label) => {
                let state = self.state.take();
                let target = self.loop_target(label.as_deref(), position, "break")?;
                target.at_break = merge(target.at_break.take(), state);
                vec![hir::Statement::Break(target.id)]
            }
            StatementKind::Continue(label) => {
                let state = self.state.take();
                let target = self.loop_target(label.as_deref(), position, "continue")?;
                target.at_continue = merge(target.at_continue.take(), state);
                vec![hir::Statement::Continue(target.id)]
            }
            StatementKind::Return(value) => {
                let value = match (value, self.result) {
                    (None, None) => None,
                    (Some(value), Some(result)) => {
                        let (ty, checked) = self.expression(value)?;
                        Some(assignable(checked, ty, result, value.position)?)
                    }
                    (Some(value), None) => {
                        return value
                            .position
                            .semantic("a void method cannot return a value");
                    }
                    (None, Some(result)) => {
                        return position.semantic(format!("must return a value of type {result}"));
                    }
                };
                self.state = None;
                vec![hir::Statement::Return(value)]
            }
        })
    }

    /// Checks a statement controlled by another one.
    fn body(&mut self, statement: &'a Statement) -> Result<Vec<hir::Statement>> {
        self.statement(statement)
    }

    fn loop_target(
        &mut self,
        label: Option<&str>,
        position: Position,
        keyword: &str,
    ) -> Result<&mut LoopContext<'a>> {
        let target = self.loops.iter_mut().rev().find(|target| match label {
            Some(label) => target.labels.iter().any(|other| other == label),
            None => true,
        });
        match (target, label) {
            (Some(target), _) => Ok(target),
            (None, Some(label)) => {
                position.semantic(format!("no loop with the label `{label}` surrounds this"))
            }
            (None, None) => position.semantic(format!("`{keyword}` outside of a loop")),
        }
    }

    fn loop_statement(&mut self, statement: &'a Loop) -> Result<Vec<hir::Statement>> {
        if let Some(label) = statement.labels.iter().find(|label| {
            let mut surrounding = self.loops.iter().flat_map(|target| target.labels);
            surrounding.any(|other| other == *label)
        }) {
            let position = statement.body.position;
            return position.semantic(format!("label `{label}` is already defined"));
        }
        let mut checked = Vec::new();
        for initializer in &statement.initializers {
            checked.extend(self.statement(initializer)?);
        }

        let id = LoopId(self.loop_count);
        self.loop_count += 1;
        let mut condition = None;
        let mut after = None;
        if !statement.is_condition_last {
            (condition, after) = self.loop_condition(statement.condition.as_ref())?;
            if is_constant(condition.as_ref(), false) {
                return statement.body.position.semantic("unreachable statement");
            }
        }

        self.loops.push(LoopContext {
            id,
            labels: &statement.labels,
            at_break: None,
            at_continue: None,
        });
        let body = self.body(&statement.body)?;
        let (at_break, at_continue) = self
            .loops
            .pop()
            .map_or((None, None), |target| (target.at_break, target.at_continue));

        self.state = merge(self.state.take(), at_continue);
        let is_repeated = self.state.is_some();
        if !is_repeated {
            self.state = self.all_assigned();
        }
        let mut update = Vec::new();
        for expression in &statement.update {
            update.extend(self.expression_statement(expression)?);
        }
        if statement.is_condition_last {
            (condition, after) = self.loop_condition(statement.condition.as_ref())?;
            if !is_repeated {
                after = None;
            }
        }
        self.state = merge(after, at_break);

        checked.push(hir::Statement::Loop(hir::Loop {
            id,
            // Without a condition, lowering knows that only `break` ends the loop.
            condition: condition.filter(|condition| !is_constant(Some(condition), true)),
            is_condition_last: statement.is_condition_last,
            body,
            update,
        }));
        Ok(checked)
    }

    /// Checks a loop condition and returns it with the state after it is false.
    fn loop_condition(
        &mut self,
        condition: Option<&'a Expression>,
    ) -> Result<(Option<hir::Expression>, State)> {
        let Some(condition) = condition else {
            return Ok((None, None));
        };
        let condition = self.condition(condition)?;
        let after = if is_constant(Some(&condition), true) {
            None
        } else {
            self.state.clone()
        };
        Ok((Some(condition), after))
    }

    fn condition(&mut self, expression: &'a Expression) -> Result<hir::Expression> {
        let (ty, checked) = self.expression(expression)?;
        if ty != JavaType::Boolean {
            return expression
                .position
                .semantic(format!("a condition must be boolean, not {ty}"));
        }
        Ok(checked)
    }

    fn expression_statement(&mut self, expression: &'a Expression) -> Result<Vec<hir::Statement>> {
        if let ExpressionKind::Call {
            qualifier,
            name,
            arguments,
        } = &expression.kind
        {
            if self.is_standard_output(qualifier) {
                return self.print(expression.position, name, arguments);
            }
            let (_, call) = self.call(expression.position, qualifier, name, arguments)?;
            return Ok(vec![hir::Statement::Expression(call)]);
        }
        let (_, checked) = self.expression(expression)?;
        Ok(vec![hir::Statement::Expression(checked)])
    }

    // Printing

    fn is_standard_output(&self, qualifier: &[String]) -> bool {
        qualifier == ["System", "out"] && !self.methods.contains_key("System")
    }

    fn print(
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
                    calls.push(hir::Statement::Runtime(&runtime::PRINT_TEXT, arguments));
                }
                Piece::Value(ty, mut value) => {
                    // Joined text is complete before any of it is printed, so all
                    // values are computed first.
                    if is_joined {
                        let local = self.new_local("piece", ty, true);
                        self.assign(local);
                        statements.push(hir::Statement::Declare(local, Some(value)));
                        value = expression(ty.nir(), hir::ExpressionKind::Local(local));
                    }
                    calls.push(print_value(ty, value));
                }
            }
        }
        statements.append(&mut calls);
        if ends_line {
            statements.push(hir::Statement::Runtime(&runtime::PRINT_LINE, Vec::new()));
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
    fn expression(&mut self, source: &'a Expression) -> Result<(JavaType, hir::Expression)> {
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
            ExpressionKind::Name(name) => {
                let local = self.read(name, position)?;
                self.local(local)
            }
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
            ExpressionKind::Assign { name, op, value } => {
                let local = self.write(name, position)?;
                let ty = self.locals[local.0].ty;
                let checked = match op {
                    None => {
                        let (value_type, checked) = self.expression(value)?;
                        assignable(checked, value_type, ty, value.position)?
                    }
                    Some(op) => {
                        self.read(name, position)?;
                        let previous = self.local(local);
                        let value = self.expression(value)?;
                        let (result, checked) = binary(position, *op, previous, value)?;
                        convert(checked, result, ty)
                    }
                };
                self.assign(local);
                let kind = hir::ExpressionKind::Assign(local, Box::new(checked));
                (ty, expression(ty.nir(), kind))
            }
            ExpressionKind::Step {
                name,
                is_increment,
                is_prefix,
            } => {
                let local = self.write(name, position)?;
                self.read(name, position)?;
                let (ty, previous) = self.local(local);
                if !ty.is_numeric() {
                    return position.semantic("`++` and `--` need a numeric variable");
                }
                let op = if *is_increment {
                    BinaryOp::Add
                } else {
                    BinaryOp::Subtract
                };
                let one = (JavaType::Int, constant(Constant::I32(1)));
                let (result, next) = binary(position, op, (ty, previous), one)?;
                let next = Box::new(convert(next, result, ty));
                let kind = if *is_prefix {
                    hir::ExpressionKind::Assign(local, next)
                } else {
                    hir::ExpressionKind::Exchange(local, next)
                };
                (ty, expression(ty.nir(), kind))
            }
            ExpressionKind::Cast(ty, operand) => {
                let (from, operand) = self.expression(operand)?;
                if from != *ty && !(from.is_numeric() && ty.is_numeric()) {
                    return position.semantic(format!("cannot convert {from} to {ty}"));
                }
                (*ty, convert(operand, from, *ty))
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
        checked.location = Some(location(position));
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
    fn call(
        &mut self,
        position: Position,
        qualifier: &[String],
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let methods = self.methods;
        if self.is_standard_output(qualifier) {
            return position.semantic(format!("`System.out.{name}` does not return a value"));
        }
        let class = match qualifier {
            [] => &*self.class.name,
            [class] if methods.contains_key(&**class) => class,
            _ => {
                let name = format!("{}.{name}", qualifier.join("."));
                return position.unsupported(format!("the method `{name}`"));
            }
        };
        let overloads = methods.get(class).and_then(|class| class.get(name));
        let Some(overloads) = overloads else {
            return position.semantic(format!("class `{class}` has no method `{name}`"));
        };

        let mut types = Vec::new();
        let mut values = Vec::new();
        for argument in arguments {
            let (ty, value) = self.expression(argument)?;
            types.push(ty);
            values.push(value);
        }
        let widens = |from: &[JavaType], to: &[JavaType]| {
            from.len() == to.len() && from.iter().zip(to).all(|(from, to)| from.widens_to(*to))
        };
        let is_visible = |method: &Signature| !method.is_private || class == self.class.name;
        let applicable: Vec<&Signature> = overloads
            .iter()
            .filter(|method| is_visible(method) && widens(&types, &method.parameters))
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
                format!("class `{class}` has no accessible method that matches `{call}`")
            } else {
                format!("the call `{call}` is ambiguous")
            });
        };
        let arguments = values
            .into_iter()
            .zip(types.iter().zip(&method.parameters))
            .map(|(value, (&from, &to))| convert(value, from, to))
            .collect();
        let call = hir::Expression {
            ty: method.result.map(JavaType::nir),
            kind: hir::ExpressionKind::Call(method.index, arguments),
            location: Some(location(position)),
        };
        Ok((method.result, call))
    }
}

fn location(position: Position) -> SourceLocation {
    SourceLocation {
        file: SourceFileId::from_raw(0),
        line: position.line,
        column: position.column,
    }
}

fn expression(ty: Type, kind: hir::ExpressionKind) -> hir::Expression {
    hir::Expression {
        ty: Some(ty),
        kind,
        location: None,
    }
}

fn constant(value: Constant) -> hir::Expression {
    expression(value.ty(), hir::ExpressionKind::Constant(value))
}

/// Whether an expression is a constant `bool` of the given value.
fn is_constant(expression: Option<&hir::Expression>, value: bool) -> bool {
    expression.is_some_and(|expression| {
        expression.kind == hir::ExpressionKind::Constant(Constant::Bool(value))
    })
}

/// Whether an expression is text, which `+` joins to other operands.
fn is_text(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Literal(Literal::Text(_)) => true,
        ExpressionKind::Binary(BinaryOp::Add, lhs, rhs) => is_text(lhs) || is_text(rhs),
        _ => false,
    }
}

/// Whether an expression uses a variable name.
fn mentions(expression: &Expression, variable: &str) -> bool {
    let any = |operands: &[&Expression]| operands.iter().any(|e| mentions(e, variable));
    match &expression.kind {
        ExpressionKind::Literal(_) => false,
        ExpressionKind::Name(name) | ExpressionKind::Step { name, .. } => name == variable,
        ExpressionKind::Call { arguments, .. } => arguments.iter().any(|e| mentions(e, variable)),
        ExpressionKind::Unary(_, operand) | ExpressionKind::Cast(_, operand) => any(&[operand]),
        ExpressionKind::Binary(_, lhs, rhs) => any(&[lhs, rhs]),
        ExpressionKind::Assign { name, value, .. } => name == variable || any(&[value]),
        ExpressionKind::Conditional(condition, then_value, else_value) => {
            any(&[condition, then_value, else_value])
        }
    }
}

/// Converts between types that are the same or both numeric.
fn convert(value: hir::Expression, from: JavaType, to: JavaType) -> hir::Expression {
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

/// Converts a value as an assignment does: by widening, or by narrowing a
/// constant that fits.
fn assignable(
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
fn narrows((from, value): (JavaType, Option<i64>), to: JavaType) -> bool {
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
    let mut result = expression(ty.nir(), kind);
    result.location = Some(location(position));
    Ok((ty, fold(result)))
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
    hir::Statement::Runtime(function, vec![value])
}
