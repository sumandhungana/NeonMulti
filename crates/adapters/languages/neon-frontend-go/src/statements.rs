//! Checks statements and turns them into HIR.

use std::collections::{HashMap, HashSet};

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir as hir;
use neon_hir::{ExpressionKind, LocalId, LoopId};
use neon_nir::{Constant, Type};

use crate::ast::{self, BinaryOp, StatementKind};
use crate::check::{Checker, Entity, Result, check_count, check_variable_type, location};
use crate::error::Position;
use crate::types::{GoType, Value};
use crate::values::{Operand, OperandKind, convert, value_of};

/// A loop or switch that `break` can leave.
pub(crate) struct Target {
    id: LoopId,
    label: Option<String>,
    is_loop: bool,
}

/// Where a value goes.
#[derive(Clone, Copy)]
enum Place {
    Blank,
    Variable(LocalId, GoType),
}

impl Checker<'_> {
    pub(crate) fn statements(
        &mut self,
        statements: &[ast::Statement],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        for statement in statements {
            self.statement(statement, None, output)?;
        }
        Ok(())
    }

    /// Checks statements that have a scope of their own.
    fn block(&mut self, statements: &[ast::Statement]) -> Result<Vec<hir::Statement>> {
        self.scopes.push(HashMap::new());
        let mut output = Vec::new();
        self.statements(statements, &mut output)?;
        self.scopes.pop();
        Ok(output)
    }

    fn statement(
        &mut self,
        statement: &ast::Statement,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = statement.position;
        match &statement.kind {
            StatementKind::Empty => {}
            StatementKind::Expression(value) => self.call_statement(value, output)?,
            StatementKind::Constants(specs) => {
                for spec in specs {
                    check_count(spec)?;
                    let values =
                        (0..spec.names.len()).map(|index| self.constant_value(spec, index));
                    let values = values.collect::<Result<Vec<_>>>()?;
                    for (name, (ty, value)) in spec.names.iter().zip(values) {
                        self.declare(name, Entity::Constant(ty, value))?;
                    }
                }
            }
            StatementKind::Variables(specs) => {
                for spec in specs {
                    self.variables(spec, output)?;
                }
            }
            StatementKind::Define(targets, values) => {
                self.define(position, targets, values, output)?;
            }
            StatementKind::Assign(targets, values) => {
                check_values(position, targets.len(), values.len())?;
                let places = targets.iter().map(|target| self.place(target));
                let places = places.collect::<Result<Vec<_>>>()?;
                self.assign(&places, values, output)?;
            }
            StatementKind::Update(target, op, value) => {
                let old = self.expression(target)?;
                let place = self.place(target)?;
                let Place::Variable(local, ty) = place else {
                    return target.position.semantic("cannot use _ as value");
                };
                let value = self.expression(value)?;
                let new = self.binary(position, *op, old, value)?;
                let new = self.assignable(new, ty, "assignment")?;
                output.push(assign(local, value_of(new)));
            }
            StatementKind::Block(statements) => {
                let block = self.block(statements)?;
                output.push(hir::Statement::Block(block));
            }
            StatementKind::If(statement) => self.if_statement(statement, output)?,
            StatementKind::For(statement) => self.for_statement(statement, label, output)?,
            StatementKind::Switch(statement) => self.switch_statement(statement, label, output)?,
            StatementKind::Labeled(name, statement) => {
                let entry = (name.position, false);
                if name.text != "_" && self.labels.insert(name.text.clone(), entry).is_some() {
                    let message = format!("label {} already defined", name.text);
                    return name.position.semantic(message);
                }
                self.statement(statement, Some(&name.text), output)?;
            }
            StatementKind::Break(label) => {
                let id = self.target(position, label.as_ref(), false)?;
                output.push(hir::Statement::Break(id));
            }
            StatementKind::Continue(label) => {
                let id = self.target(position, label.as_ref(), true)?;
                output.push(hir::Statement::Continue(id));
            }
            StatementKind::Fallthrough => {
                return position.semantic("fallthrough statement out of place");
            }
            StatementKind::Return(values) => self.return_statement(position, values, output)?,
        }
        Ok(())
    }

    // Variables

    fn variables(
        &mut self,
        spec: &ast::VariableSpec,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let ty = spec.ty.as_ref();
        let ty = ty.map(|ty| self.variable_type(ty)).transpose()?;
        if let (Some(ty), true) = (ty, spec.values.is_empty()) {
            for name in &spec.names {
                let local = self.declare_variable(name, ty)?;
                output.push(hir::Statement::Declare(local, None));
            }
            return Ok(());
        }
        check_values(spec.names[0].position, spec.names.len(), spec.values.len())?;
        // The names are only known after the declaration.
        let mut values = Vec::new();
        for value in &spec.values {
            let value = self.expression(value)?;
            values.push(match ty {
                Some(ty) => self.assignable(value, ty, "variable declaration")?,
                None => self.stored(value)?,
            });
        }
        for (name, value) in spec.names.iter().zip(values) {
            let local = self.declare_variable(name, value.ty)?;
            output.push(hir::Statement::Declare(local, Some(value_of(value))));
        }
        Ok(())
    }

    /// Gives a value the type that a variable with it has.
    fn stored(&mut self, value: Operand) -> Result<Operand> {
        check_variable_type(value.ty, value.position)?;
        let ty = value.ty.default();
        self.assignable(value, ty, "assignment")
    }

    fn define(
        &mut self,
        position: Position,
        targets: &[ast::Expression],
        values: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        check_values(position, targets.len(), values.len())?;
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for target in targets {
            let ast::ExpressionKind::Name(text) = &target.kind else {
                return target.position.semantic("non-name on left side of :=");
            };
            if text != "_" && !seen.insert(text) {
                let message = format!("{text} repeated on left side of :=");
                return target.position.semantic(message);
            }
            let scope = self.scopes.last();
            let existing = scope.and_then(|scope| scope.get(text)).cloned();
            names.push(match existing {
                _ if text == "_" => (None, Some(Place::Blank)),
                Some(_) => (None, Some(self.place(target)?)),
                None => {
                    let text = text.clone();
                    let position = target.position;
                    (Some(ast::Name { text, position }), None)
                }
            });
        }
        if names.iter().all(|(name, _)| name.is_none()) {
            return position.semantic("no new variables on left side of :=");
        }
        let mut converted = Vec::new();
        for (value, (_, place)) in values.iter().zip(&names) {
            let value = self.expression(value)?;
            converted.push(match place {
                Some(Place::Variable(_, ty)) => self.assignable(value, *ty, "assignment")?,
                Some(Place::Blank) => self.discarded(value)?,
                None => self.stored(value)?,
            });
        }
        let types: Vec<GoType> = converted.iter().map(|value| value.ty).collect();
        let values = self.all_values(converted, output);
        for (((name, place), ty), value) in names.into_iter().zip(types).zip(values) {
            match (name, place, value) {
                (Some(name), _, value) => {
                    let local = self.declare_variable(&name, ty)?;
                    output.push(hir::Statement::Declare(local, value));
                }
                (None, Some(place), Some(value)) => store(place, value, output),
                _ => {}
            }
        }
        Ok(())
    }

    /// Checks the value for `_`, which can be a constant string as well.
    fn discarded(&mut self, value: Operand) -> Result<Operand> {
        let ty = value.ty.default();
        self.assignable(value, ty, "assignment")
    }

    /// Finds the variable to assign, which does not count as using it.
    fn place(&mut self, target: &ast::Expression) -> Result<Place> {
        let position = target.position;
        match &target.kind {
            ast::ExpressionKind::Group(inner) => self.place(inner),
            ast::ExpressionKind::Name(name) if name == "_" => Ok(Place::Blank),
            ast::ExpressionKind::Name(name) => match self.lookup(name) {
                Some(Entity::Variable(local, ty)) => Ok(Place::Variable(local, ty)),
                Some(_) => position.semantic(format!("cannot assign to {name}")),
                None => self.unknown(name, position),
            },
            _ => position.semantic("cannot assign to this expression"),
        }
    }

    fn assign(
        &mut self,
        places: &[Place],
        values: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut converted = Vec::new();
        for (value, place) in values.iter().zip(places) {
            let value = self.expression(value)?;
            converted.push(match *place {
                Place::Variable(_, ty) => self.assignable(value, ty, "assignment")?,
                Place::Blank => self.discarded(value)?,
            });
        }
        let values = self.all_values(converted, output);
        for (&place, value) in places.iter().zip(values) {
            if let Some(value) = value {
                store(place, value, output);
            }
        }
        Ok(())
    }

    /// Evaluates several values before any of them is stored. There is none for a constant
    /// string.
    fn all_values(
        &mut self,
        values: Vec<Operand>,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<Option<hir::Expression>> {
        let is_single = values.len() == 1;
        let mut results = Vec::new();
        for value in values {
            if value.ty == GoType::String {
                results.push(None);
                continue;
            }
            let value = value_of(value);
            results.push(Some(if is_single {
                value
            } else {
                self.keep(value, output)
            }));
        }
        results
    }

    /// Evaluates an expression now, and returns one for its value that has no effects.
    pub(crate) fn keep(
        &mut self,
        value: hir::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let (ty, location) = (value.ty, value.location);
        let ((ExpressionKind::Constant(_), _) | (_, None)) = (&value.kind, ty) else {
            let local = self.temporary(ty.unwrap_or(Type::Bool));
            output.push(hir::Statement::Declare(local, Some(value)));
            return hir::Expression {
                ty,
                kind: ExpressionKind::Local(local),
                location,
            };
        };
        value
    }

    // Calls

    fn call_statement(
        &mut self,
        value: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut call = value;
        while let ast::ExpressionKind::Group(inner) = &call.kind {
            call = inner;
        }
        if let ast::ExpressionKind::Call(callee, arguments) = &call.kind {
            if let Some(name) = self.format_function(callee)? {
                if name != "Println" {
                    let feature = format!("`fmt.{name}`");
                    return callee.position.unsupported(feature);
                }
                return self.print_line(call.position, arguments, output);
            }
            if let Some(index) = self.called_function(callee)? {
                let call = self.call(call.position, index, arguments)?;
                output.push(hir::Statement::Expression(call));
                return Ok(());
            }
        }
        let operand = self.expression(value)?;
        let message = format!("a value of type {} is not used", operand.ty);
        value.position.semantic(message)
    }

    fn print_line(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        // All arguments are evaluated before anything is printed.
        let mut values = Vec::new();
        for argument in arguments {
            let value = self.expression(argument)?;
            let ty = value.ty.default();
            let mut value = self.assignable(value, ty, "argument to fmt.Println")?;
            if let OperandKind::Value(expression) = value.kind {
                value.kind = OperandKind::Value(self.keep(expression, output));
            }
            values.push(value);
        }
        // Text that is known now is printed together.
        let mut text = Vec::new();
        for (index, value) in values.into_iter().enumerate() {
            if index > 0 {
                text.push(b' ');
            }
            match value.kind {
                OperandKind::Constant(Value::Text(bytes)) => text.extend(bytes),
                OperandKind::Constant(Value::Bool(value)) => {
                    text.extend(value.to_string().into_bytes());
                }
                _ => {
                    print_text(position, &mut text, output);
                    output.push(print_value(position, value));
                }
            }
        }
        text.push(b'\n');
        print_text(position, &mut text, output);
        Ok(())
    }

    fn return_statement(
        &mut self,
        position: Position,
        values: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let value = match (self.result, values) {
            (None, []) => None,
            (Some(ty), [value]) => {
                let value = self.expression(value)?;
                Some(value_of(self.assignable(value, ty, "return statement")?))
            }
            (Some(ty), []) => {
                let Some((name, local)) = self.result_variable.clone() else {
                    return position.semantic("not enough return values");
                };
                if name != "_"
                    && !matches!(self.lookup(&name), Some(Entity::Variable(found, _)) if found == local)
                {
                    let message = format!("result parameter {name} not in scope at return");
                    return position.semantic(message);
                }
                Some(hir::Expression {
                    ty: Some(ty.nir()),
                    kind: ExpressionKind::Local(local),
                    location: None,
                })
            }
            _ => return position.semantic("too many return values"),
        };
        output.push(hir::Statement::Return(value));
        Ok(())
    }

    // Control flow

    fn condition(&mut self, condition: &ast::Expression) -> Result<hir::Expression> {
        let value = self.expression(condition)?;
        if value.ty != GoType::Bool {
            let message = format!("a condition of type {} must be boolean", value.ty);
            return condition.position.semantic(message);
        }
        Ok(value_of(value))
    }

    fn if_statement(
        &mut self,
        statement: &ast::If,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            self.statement(init, None, &mut statements)?;
        }
        let condition = self.condition(&statement.condition)?;
        let then_body = self.block(&statement.then_body)?;
        let mut else_body = Vec::new();
        if let Some(otherwise) = &statement.otherwise {
            self.statement(otherwise, None, &mut else_body)?;
        }
        self.scopes.pop();
        statements.push(hir::Statement::If {
            condition,
            then_body,
            else_body,
        });
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    fn for_statement(
        &mut self,
        statement: &ast::For,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            self.statement(init, None, &mut statements)?;
        }
        let condition = statement.condition.as_ref();
        let condition = condition.map(|condition| self.condition(condition));
        let condition = condition.transpose()?;
        let mut update = Vec::new();
        if let Some(post) = &statement.post {
            self.statement(post, None, &mut update)?;
        }
        let id = self.new_loop();
        self.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: true,
        });
        let body = self.block(&statement.body)?;
        self.targets.pop();
        self.scopes.pop();
        statements.push(hir::Statement::Loop(hir::Loop {
            id,
            condition,
            is_condition_last: false,
            body,
            update,
        }));
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    /// Finds the loop or switch that a `break` or `continue` refers to.
    fn target(
        &mut self,
        position: Position,
        label: Option<&ast::Name>,
        is_continue: bool,
    ) -> Result<LoopId> {
        let word = if is_continue { "continue" } else { "break" };
        let Some(label) = label else {
            let mut targets = self.targets.iter().rev();
            return match targets.find(|target| target.is_loop || !is_continue) {
                Some(target) => Ok(target.id),
                None if is_continue => position.semantic("continue is not in a loop"),
                None => position.semantic("break is not in a loop or switch"),
            };
        };
        let Some((_, is_used)) = self.labels.get_mut(&label.text) else {
            let message = format!("{word} label not defined: {}", label.text);
            return label.position.semantic(message);
        };
        *is_used = true;
        let mut targets = self.targets.iter().rev();
        match targets.find(|target| target.label.as_ref() == Some(&label.text)) {
            Some(target) if target.is_loop || !is_continue => Ok(target.id),
            _ => {
                let message = format!("invalid {word} label {}", label.text);
                label.position.semantic(message)
            }
        }
    }

    fn switch_statement(
        &mut self,
        statement: &ast::Switch,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            self.statement(init, None, &mut statements)?;
        }
        let mut tag = None;
        if let Some(value) = &statement.tag {
            let value = self.expression(value)?;
            let mut value = self.discarded(value)?;
            if let OperandKind::Value(expression) = value.kind {
                value.kind = OperandKind::Value(self.keep(expression, &mut statements));
            }
            tag = Some(value);
        }

        let mut cases = self.cases(statement, tag.as_ref())?;
        let value = match (tag, constant_labels(&cases)) {
            // Comparing with numbers needs no statements.
            (
                Some(Operand {
                    kind: OperandKind::Value(value),
                    ty,
                    ..
                }),
                Some(labels),
            ) if ty.is_integer() => {
                for (case, labels) in cases.iter_mut().zip(labels) {
                    case.labels = labels;
                }
                value
            }
            _ => self.choose_case(&mut cases, &mut statements),
        };

        let id = self.new_loop();
        self.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: false,
        });
        let mut output_cases = Vec::new();
        for (index, (clause, case)) in statement.clauses.iter().zip(cases).enumerate() {
            let mut body = &clause.body[..];
            let mut falls_through = false;
            if let Some((last, others)) = body.split_last()
                && matches!(last.kind, StatementKind::Fallthrough)
            {
                if index + 1 == statement.clauses.len() {
                    let message = "cannot fallthrough final case in switch";
                    return last.position.semantic(message);
                }
                body = others;
                falls_through = true;
            }
            let mut body = self.block(body)?;
            if !falls_through {
                body.push(hir::Statement::Break(id));
            }
            output_cases.push(hir::Case {
                labels: case.labels,
                is_default: clause.values.is_empty(),
                body,
            });
        }
        self.targets.pop();
        self.scopes.pop();
        statements.push(hir::Statement::Switch(hir::Switch {
            id,
            value,
            cases: output_cases,
        }));
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    /// Checks the values of all cases. Without a tag, they are conditions.
    fn cases(&mut self, statement: &ast::Switch, tag: Option<&Operand>) -> Result<Vec<Case>> {
        let mut seen = HashSet::new();
        let mut cases = Vec::new();
        for clause in &statement.clauses {
            let mut case = Case::default();
            for value in &clause.values {
                let position = value.position;
                let Some(tag) = tag else {
                    let condition = self.condition(value)?;
                    case.conditions.push((None, condition));
                    continue;
                };
                let mut value = self.expression(value)?;
                if value.ty.is_untyped() && tag.ty.is_numeric() {
                    value = convert(self, value, tag.ty, "switch case")?;
                }
                let constant = match &value.kind {
                    OperandKind::Constant(constant) => Some(constant.clone()),
                    _ => None,
                };
                if let Some(constant) = &constant
                    && value.ty == tag.ty
                    && tag.ty != GoType::Bool
                    && !seen.insert(constant.clone())
                {
                    let message = format!("duplicate case {constant} in expression switch");
                    return position.semantic(message);
                }
                let label = match &constant {
                    Some(Value::Number(number)) => Some(tag.ty.constant(number)),
                    _ => None,
                };
                let equal = self.binary(position, BinaryOp::Equal, tag.clone(), value)?;
                case.conditions.push((label, value_of(equal)));
            }
            cases.push(case);
        }
        Ok(cases)
    }

    /// Evaluates the conditions of all cases in order until one is true, and returns its
    /// position, which becomes the label of the case.
    fn choose_case(
        &mut self,
        cases: &mut [Case],
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let index_constant = |index: usize| {
            let index = i32::try_from(index).unwrap_or(i32::MAX);
            constant(Constant::I32(index))
        };
        let chosen = self.temporary(Type::I32);
        let none = constant(Constant::I32(-1));
        output.push(hir::Statement::Declare(chosen, Some(none)));
        // Leaving this is how the first true condition skips the others.
        let id = self.new_loop();
        let mut body = Vec::new();
        for (index, case) in cases.iter_mut().enumerate() {
            for (_, condition) in std::mem::take(&mut case.conditions) {
                body.push(hir::Statement::If {
                    condition,
                    then_body: vec![
                        assign(chosen, index_constant(index)),
                        hir::Statement::Break(id),
                    ],
                    else_body: Vec::new(),
                });
            }
            case.labels = vec![Constant::I32(i32::try_from(index).unwrap_or(i32::MAX))];
        }
        output.push(hir::Statement::Switch(hir::Switch {
            id,
            value: index_constant(0),
            cases: vec![hir::Case {
                labels: Vec::new(),
                is_default: true,
                body,
            }],
        }));
        hir::Expression {
            ty: Some(Type::I32),
            kind: ExpressionKind::Local(chosen),
            location: None,
        }
    }
}

/// The values of a case in a switch.
#[derive(Default)]
struct Case {
    /// Whether each value matches, with the value itself if it is a constant number.
    conditions: Vec<(Option<Constant>, hir::Expression)>,
    labels: Vec<Constant>,
}

/// Returns the values of each case if all of them are constant numbers.
fn constant_labels(cases: &[Case]) -> Option<Vec<Vec<Constant>>> {
    let labels = |case: &Case| case.conditions.iter().map(|(label, _)| *label).collect();
    cases.iter().map(labels).collect()
}

fn check_values(position: Position, targets: usize, values: usize) -> Result<()> {
    if targets == values {
        return Ok(());
    }
    let message = format!("assignment mismatch: {targets} on the left but {values} on the right");
    position.semantic(message)
}

fn constant(constant: Constant) -> hir::Expression {
    hir::Expression {
        ty: Some(constant.ty()),
        kind: ExpressionKind::Constant(constant),
        location: None,
    }
}

fn assign(local: LocalId, value: hir::Expression) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: value.ty,
        location: value.location,
        kind: ExpressionKind::Assign(local, Box::new(value)),
    })
}

fn store(place: Place, value: hir::Expression, output: &mut Vec<hir::Statement>) {
    output.push(match place {
        Place::Variable(local, _) => assign(local, value),
        Place::Blank => hir::Statement::Expression(value),
    });
}

/// Calls a runtime function that returns nothing.
pub(crate) fn runtime_call(
    position: Position,
    function: &'static RuntimeFunction,
    arguments: Vec<hir::Expression>,
) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: ExpressionKind::RuntimeCall(function, arguments),
        location: Some(location(position)),
    })
}

/// The address and the length of text.
pub(crate) fn text_arguments(text: &[u8]) -> Vec<hir::Expression> {
    let address = hir::Expression {
        ty: Some(Type::Ptr),
        kind: ExpressionKind::Data(text.to_vec()),
        location: None,
    };
    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
    vec![address, constant(Constant::I64(length))]
}

/// Prints text and clears it.
fn print_text(position: Position, text: &mut Vec<u8>, output: &mut Vec<hir::Statement>) {
    if !text.is_empty() {
        let arguments = text_arguments(text);
        output.push(runtime_call(position, &runtime::PRINT_TEXT, arguments));
        text.clear();
    }
}

fn print_value(position: Position, value: Operand) -> hir::Statement {
    let ty = value.ty;
    let mut value = value_of(value);
    let (function, op, target) = match ty {
        GoType::Bool => (
            &runtime::PRINT_BOOL,
            Some(neon_nir::ConvertOp::ZExt),
            Type::I32,
        ),
        GoType::Float32 => (&runtime::GO_PRINT_F32, None, Type::F32),
        GoType::Float64 => (&runtime::GO_PRINT_F64, None, Type::F64),
        ty if ty.is_unsigned() => {
            let op = ty.conversion_to(GoType::Uint64);
            (&runtime::PRINT_U64, op, Type::I64)
        }
        ty => (
            &runtime::PRINT_I64,
            ty.conversion_to(GoType::Int64),
            Type::I64,
        ),
    };
    if let Some(op) = op {
        value = hir::Expression {
            ty: Some(target),
            kind: ExpressionKind::Convert(op, Box::new(value)),
            location: None,
        };
    }
    runtime_call(position, function, vec![value])
}

/// Whether control never reaches the end of statements, by the rules of the language.
pub(crate) fn list_terminates(statements: &[ast::Statement]) -> bool {
    let mut statements = statements.iter().rev();
    statements
        .find(|statement| !matches!(statement.kind, StatementKind::Empty))
        .is_some_and(|last| terminates(last, None))
}

fn terminates(statement: &ast::Statement, label: Option<&str>) -> bool {
    match &statement.kind {
        StatementKind::Return(_) => true,
        StatementKind::Block(statements) => list_terminates(statements),
        StatementKind::If(statement) => {
            let otherwise = statement.otherwise.as_ref();
            list_terminates(&statement.then_body)
                && otherwise.is_some_and(|otherwise| terminates(otherwise, None))
        }
        StatementKind::For(statement) => {
            statement.condition.is_none() && !has_break(&statement.body, label, true)
        }
        StatementKind::Switch(statement) => {
            let mut clauses = statement.clauses.iter();
            clauses.clone().any(|clause| clause.values.is_empty())
                && clauses.all(|clause| {
                    let falls_through = clause
                        .body
                        .last()
                        .is_some_and(|last| matches!(last.kind, StatementKind::Fallthrough));
                    (falls_through || list_terminates(&clause.body))
                        && !has_break(&clause.body, label, true)
                })
        }
        StatementKind::Labeled(name, statement) => terminates(statement, Some(&name.text)),
        _ => false,
    }
}

/// Whether a `break` in statements leaves the loop or switch around them. Without a label, it
/// does so only if it is not within another one, which `is_direct` tells.
fn has_break(statements: &[ast::Statement], label: Option<&str>, is_direct: bool) -> bool {
    statements
        .iter()
        .any(|statement| breaks(statement, label, is_direct))
}

fn breaks(statement: &ast::Statement, label: Option<&str>, is_direct: bool) -> bool {
    match &statement.kind {
        StatementKind::Break(None) => is_direct,
        StatementKind::Break(Some(name)) => label == Some(&name.text),
        StatementKind::Block(statements) => has_break(statements, label, is_direct),
        StatementKind::If(statement) => {
            let otherwise = statement.otherwise.as_ref();
            has_break(&statement.then_body, label, is_direct)
                || otherwise.is_some_and(|otherwise| breaks(otherwise, label, is_direct))
        }
        StatementKind::For(statement) => has_break(&statement.body, label, false),
        StatementKind::Switch(statement) => {
            let mut clauses = statement.clauses.iter();
            clauses.any(|clause| has_break(&clause.body, label, false))
        }
        StatementKind::Labeled(_, statement) => breaks(statement, label, is_direct),
        _ => false,
    }
}
