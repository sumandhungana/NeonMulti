//! Checks statements, including the rules on reachability and on variables being
//! assigned before use, and the conditions that decide them.

use std::collections::HashMap;

use neon_hir::{self as hir, LocalId, LoopId};
use neon_nir::{Constant, Type};

use crate::ast::{
    BinaryOp, Binding, Expression, ExpressionKind, ForEach, Loop, Statement, StatementKind, Switch,
    TypeName, UnaryOp,
};
use crate::calls::Given;
use crate::check::{MethodChecker, Name, Pending, Receiver, Result, Variable};
use crate::classes::ClassIndex;
use crate::error::{JavaError, Position};
use crate::exceptions::Exit;
use crate::fold::{constant_value, fold, integer_value};
use crate::generics::Context;
use crate::types::{JavaType, OBJECT};
use crate::values::{
    array_element, assignable, convert, expression, narrows, string, string_value, unary,
};

/// Which variables are certainly assigned, by identifier, or `None` where control
/// cannot reach. Variables beyond the end are not assigned.
pub(crate) type State = Option<Vec<bool>>;

/// Combines the states of two paths that meet.
pub(crate) fn merge(left: State, right: State) -> State {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.iter().zip(&right).map(|(&l, &r)| l && r).collect()),
        (state, None) | (None, state) => state,
    }
}

/// What a surrounding statement lets `break`, `continue` and `yield` do.
#[derive(Clone)]
pub(crate) enum TargetKind {
    /// With the state at each `continue`.
    Loop(State),
    Switch,
    SwitchExpression(Results),
    /// The part of a `try` that `finally` follows. Jumps out of it set the variable
    /// `action` to say where to continue afterwards.
    Finally {
        action: LocalId,
        /// With the state at each.
        exits: Vec<(Exit, State)>,
    },
}

/// The types of the results of a switch expression, with the values of constants.
type ResultTypes = Vec<(JavaType, Option<i64>)>;

/// The type that the context of a switch expression gives to each result.
#[derive(Clone, Copy)]
pub(crate) enum Expected {
    /// The results are assigned to a variable of this type.
    Assignment(JavaType),
    /// The results are cast to this type.
    Cast(JavaType),
}

impl Expected {
    const fn ty(self) -> JavaType {
        match self {
            Self::Assignment(ty) | Self::Cast(ty) => ty,
        }
    }
}

/// The results of a switch expression.
#[derive(Clone)]
pub(crate) struct Results {
    /// The variable that holds the result.
    local: LocalId,
    /// The type that the context requires, if it does.
    expected: Option<Expected>,
    /// The types and constant values, unless the type is given.
    found: ResultTypes,
}

/// A loop or switch around the current statement.
#[derive(Clone)]
pub(crate) struct JumpTarget<'a> {
    pub(crate) id: LoopId,
    labels: &'a [String],
    pub(crate) at_break: State,
    pub(crate) kind: TargetKind,
}

/// What a statement can change even if it has an error.
struct Before<'a> {
    this: Option<LocalId>,
    flags: (bool, bool, bool),
    pending: Option<Pending>,
    expected: Context,
    scope: Vec<(&'a str, Name)>,
    state: State,
    targets: Vec<JumpTarget<'a>>,
    thrown: usize,
    caught: HashMap<LocalId, Vec<JavaType>>,
    return_value: Option<LocalId>,
    open_results: Option<Vec<JavaType>>,
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    // Statements

    pub(crate) fn block(&mut self, statements: &'a [Statement]) -> Result<Vec<hir::Statement>> {
        let outer = self.scope.len();
        let mut checked = Vec::new();
        for statement in statements {
            checked.extend(self.statement(statement)?);
            if self.has_failed && self.state.is_none() {
                // The others cannot be reached anymore.
                break;
            }
        }
        self.scope.truncate(outer);
        Ok(checked)
    }

    fn statement(&mut self, statement: &'a Statement) -> Result<Vec<hir::Statement>> {
        if !self.classes.is_dependency(self.class) || self.is_probing || self.state.is_none() {
            return self.checked_statement(statement);
        }
        // Not everything in a library has to be supported. What is not ends the program if it
        // gets there.
        let before = Before {
            this: self.this,
            flags: (self.is_constructor, self.is_creating, self.is_block),
            pending: self.pending,
            expected: self.expected,
            scope: self.scope.clone(),
            state: self.state.clone(),
            targets: self.targets.clone(),
            thrown: self.thrown.len(),
            caught: self.caught.clone(),
            return_value: self.return_value,
            open_results: self.open_results.clone(),
        };
        let pattern_variables = std::mem::take(&mut self.pattern_variables);
        let result = self.checked_statement(statement);
        self.pattern_variables = pattern_variables;
        result.or_else(|error| {
            self.this = before.this;
            (self.is_constructor, self.is_creating, self.is_block) = before.flags;
            self.pending = before.pending;
            self.expected = before.expected;
            self.scope = before.scope;
            self.state = before.state;
            self.targets = before.targets;
            self.thrown.truncate(before.thrown);
            self.caught = before.caught;
            self.return_value = before.return_value;
            self.open_results = before.open_results;
            Ok(self.unsupported(&error))
        })
    }

    /// Creates statements that end the program because of an error in a library that it uses.
    pub(crate) fn unsupported(&mut self, error: &JavaError) -> Vec<hir::Statement> {
        self.has_failed = true;
        self.state = None;
        let message = self.classes.note_unsupported(error);
        let message = string(&message.encode_utf16().collect::<Vec<_>>());
        let mut call =
            self.library_call("$Throw", "unsupported", &[JavaType::String], vec![message]);
        call.location = self.location(Position {
            file: error.file,
            line: error.line,
            column: error.column,
        });
        vec![
            hir::Statement::Expression(call),
            hir::Statement::Unreachable,
        ]
    }

    fn checked_statement(&mut self, statement: &'a Statement) -> Result<Vec<hir::Statement>> {
        let outer = std::mem::take(&mut self.pattern_variables);
        let mut checked = self.statement_kind(statement)?;
        self.declare_pattern_variables(&mut checked);
        self.pattern_variables = outer;
        Ok(checked)
    }

    /// Begins the lifetime of the variables in `instanceof` patterns in front of
    /// the code that has them.
    pub(crate) fn declare_pattern_variables(&mut self, statements: &mut Vec<hir::Statement>) {
        for local in self.pattern_variables.drain(..) {
            statements.insert(0, hir::Statement::Declare(local, None));
        }
    }

    fn statement_kind(&mut self, statement: &'a Statement) -> Result<Vec<hir::Statement>> {
        let position = statement.position;
        if self.state.is_none() {
            return position.semantic("unreachable statement");
        }
        Ok(match &statement.kind {
            StatementKind::Empty => Vec::new(),
            StatementKind::Class(name) => self.local_class(position, name)?,
            StatementKind::Declare {
                ty,
                is_final,
                variables,
            } => {
                let mut declarations = Vec::new();
                for variable in variables {
                    let ty = match variable.ty.as_ref().or(ty.as_ref()) {
                        Some(ty) => Some(self.resolve(ty)?),
                        None => None,
                    };
                    let position = variable.position;
                    self.require_new(&variable.name, position)?;
                    let Some(value) = &variable.value else {
                        let Some(ty) = ty else {
                            return position.semantic("`var` needs an initial value");
                        };
                        let local = self.declare(&variable.name, position, ty, *is_final)?;
                        if *is_final {
                            self.declare_blank(Variable::Local(local), local);
                        }
                        declarations.push(hir::Statement::Declare(local, None));
                        continue;
                    };
                    // Java already sees the variable in its own initial value,
                    // where it can be assigned but not read.
                    let entry = self.scope.len();
                    self.scope.push((&variable.name, Name::BeingDeclared));
                    let (ty, checked) = match ty {
                        Some(ty) => (ty, self.assigned_expression(value, ty)?),
                        None => self.expression(value)?,
                    };
                    // The initial value may have added variables of patterns after it.
                    self.scope.remove(entry);
                    let local = self.declare(&variable.name, position, ty, *is_final)?;
                    self.assign(local);
                    if *is_final {
                        self.set_constant(local, &checked);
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
                let (condition, if_true, if_false) = self.condition(condition)?;
                self.state = if_true;
                let then_body = self.body(then_body)?;
                let after_then = std::mem::replace(&mut self.state, if_false);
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
            StatementKind::ForEach(statement) => {
                let outer = self.scope.len();
                let checked = self.for_each(statement)?;
                self.scope.truncate(outer);
                vec![hir::Statement::Block(checked)]
            }
            StatementKind::Switch(switch) => {
                vec![hir::Statement::Block(
                    self.switch_statement(position, switch)?,
                )]
            }
            StatementKind::ConstructorCall { .. } => {
                return position.semantic(
                    "`this(...)` and `super(...)` must be the first statement of a constructor",
                );
            }
            StatementKind::Yield(value) => self.yield_statement(position, value)?,
            StatementKind::Break(label) => {
                let id = self.jump_target(label.as_deref(), position, true)?;
                self.leave(Exit::Break(id))
            }
            StatementKind::Continue(label) => {
                let id = self.jump_target(label.as_deref(), position, false)?;
                self.leave(Exit::Continue(id))
            }
            StatementKind::Throw(value) => self.throw_statement(value)?,
            StatementKind::Try(statement) => {
                vec![hir::Statement::Block(self.try_statement(statement)?)]
            }
            StatementKind::Return(value) => {
                let is_expression = |target: &JumpTarget<'_>| {
                    matches!(target.kind, TargetKind::SwitchExpression(_))
                };
                if self.targets.iter().any(is_expression) {
                    return position.semantic("cannot jump out of a switch expression");
                }
                if self.is_block {
                    return position.semantic("`return` outside of a method");
                }
                let value = match (value, self.result) {
                    (None, None) => None,
                    (Some(value), Some(_)) => Some(self.returned_value(value)?),
                    (Some(value), None) => {
                        return value
                            .position
                            .semantic("a void method cannot return a value");
                    }
                    (None, Some(result)) => {
                        return position.semantic(format!("must return a value of type {result}"));
                    }
                };
                if self.is_constructor {
                    self.check_blank_fields(position)?;
                }
                self.has_returned = true;
                if !self.is_in_finally(0) {
                    self.state = None;
                    return Ok(vec![hir::Statement::Return(value)]);
                }
                let mut statements = Vec::new();
                let local = value.map(|value| {
                    let ty = self.returned.or(self.result).unwrap_or(JavaType::Int);
                    let local = match self.return_value {
                        Some(local) => local,
                        None => self.new_local("result", ty, false),
                    };
                    let kind = hir::ExpressionKind::Assign(local, Box::new(value));
                    let assignment = expression(ty.nir(), kind);
                    statements.push(hir::Statement::Expression(assignment));
                    local
                });
                self.return_value = local;
                statements.extend(self.leave(Exit::Return(local)));
                statements
            }
        })
    }

    /// Checks a statement controlled by another one.
    fn body(&mut self, statement: &'a Statement) -> Result<Vec<hir::Statement>> {
        self.statement(statement)
    }

    /// Finds what a `break` or `continue` refers to.
    fn jump_target(
        &self,
        label: Option<&str>,
        position: Position,
        is_break: bool,
    ) -> Result<LoopId> {
        let mut is_inside_expression = false;
        let found = self.targets.iter().rposition(|target| {
            is_inside_expression |= matches!(target.kind, TargetKind::SwitchExpression(_));
            is_inside_expression
                || match label {
                    Some(label) => target.labels.iter().any(|other| other == label),
                    None => match target.kind {
                        TargetKind::Loop(_) => true,
                        TargetKind::Switch | TargetKind::SwitchExpression(_) => is_break,
                        TargetKind::Finally { .. } => false,
                    },
                }
        });
        match (found, label) {
            _ if is_inside_expression => {
                position.semantic("cannot jump out of a switch expression")
            }
            (Some(index), _) => Ok(self.targets[index].id),
            (None, Some(label)) => {
                position.semantic(format!("no loop with the label `{label}` surrounds this"))
            }
            (None, None) if is_break => position.semantic("`break` outside of a loop or switch"),
            (None, None) => position.semantic("`continue` outside of a loop"),
        }
    }

    /// How many loops surround the current statement.
    pub(crate) fn loop_depth(&self) -> usize {
        let is_loop = |target: &&JumpTarget<'_>| matches!(target.kind, TargetKind::Loop(_));
        self.targets.iter().filter(is_loop).count()
    }

    pub(crate) fn new_target_id(&mut self) -> LoopId {
        let id = LoopId(self.target_count);
        self.target_count += 1;
        id
    }

    pub(crate) fn push_target(&mut self, labels: &'a [String], kind: TargetKind) -> LoopId {
        let id = self.new_target_id();
        self.targets.push(JumpTarget {
            id,
            labels,
            at_break: None,
            kind,
        });
        id
    }

    /// Checks a switch statement.
    fn switch_statement(
        &mut self,
        position: Position,
        switch: &'a Switch,
    ) -> Result<Vec<hir::Statement>> {
        let id = self.push_target(&[], TargetKind::Switch);
        let (statements, before) = self.cases(position, switch, id)?;
        let at_break = self.targets.pop().and_then(|target| target.at_break);
        let skipped = if switch.cases.iter().any(|case| case.is_default) {
            None
        } else {
            before
        };
        self.state = merge(at_break, skipped);
        Ok(statements)
    }

    /// Checks a switch expression. Its results are converted to the expected type,
    /// or to one that suits them all.
    pub(crate) fn switch_expression(
        &mut self,
        position: Position,
        switch: &'a Switch,
        expected: Option<Expected>,
    ) -> Result<(JavaType, hir::Expression)> {
        let (ty, _, value) = self.switch_value(position, switch, expected)?;
        Ok((ty, value))
    }

    /// Checks a switch expression that is an argument of a call.
    pub(crate) fn switch_argument(
        &mut self,
        position: Position,
        switch: &'a Switch,
    ) -> Result<(JavaType, hir::Expression)> {
        let (ty, found, value) = self.switch_value(position, switch, None)?;
        if !ty.is_reference() && found.iter().any(|&(other, _)| other != ty) {
            return position
                .unsupported("switch expressions with results of different types as arguments");
        }
        Ok((ty, value))
    }

    /// Checks a switch expression and also returns the types of its results,
    /// unless a type is expected.
    fn switch_value(
        &mut self,
        position: Position,
        switch: &'a Switch,
        expected: Option<Expected>,
    ) -> Result<(JavaType, ResultTypes, hir::Expression)> {
        // The type is corrected below if none is expected.
        let local = self.new_local("result", expected.map_or(JavaType::Int, Expected::ty), true);
        let results = Results {
            local,
            expected,
            found: Vec::new(),
        };
        let id = self.push_target(&[], TargetKind::SwitchExpression(results));
        let (mut statements, _) = self.cases(position, switch, id)?;
        let mut found = Vec::new();
        self.state = None;
        if let Some(target) = self.targets.pop() {
            self.state = target.at_break;
            if let TargetKind::SwitchExpression(results) = target.kind {
                found = results.found;
            }
        }
        if self.state.is_none() {
            return position.semantic("a switch expression needs a result");
        }
        let ty = match expected {
            Some(expected) => expected.ty(),
            None => match common_type(&found) {
                Some(ty) => ty,
                None => {
                    return position.semantic("the results of this switch have unrelated types");
                }
            },
        };
        if expected.is_none() {
            self.set_type(local, ty);
            let mut types = found.iter().map(|&(from, _)| from);
            convert_results(
                &mut statements,
                local,
                ty,
                &mut |value| match types.next() {
                    Some(from) => self.fit(value, from, ty),
                    None => value,
                },
            );
        }
        statements.insert(0, hir::Statement::Declare(local, None));
        let value = Box::new(expression(ty.nir(), hir::ExpressionKind::Local(local)));
        let kind = hir::ExpressionKind::Sequence(statements, value);
        Ok((ty, found, expression(ty.nir(), kind)))
    }

    /// Checks the value and cases of a switch. Also returns the state before the
    /// first case.
    fn cases(
        &mut self,
        position: Position,
        switch: &'a Switch,
        id: LoopId,
    ) -> Result<(Vec<hir::Statement>, State)> {
        let value = self.expression(&switch.value)?;
        let (ty, value) = self.unbox(value);
        let is_text = ty == JavaType::String;
        let enumeration = self.classes.enumeration(ty);
        if !is_text && enumeration.is_none() && (!ty.is_integral() || ty == JavaType::Long) {
            return switch
                .value
                .position
                .semantic(format!("cannot switch on a value of type {ty}"));
        }
        let is_expression = self
            .targets
            .last()
            .is_some_and(|target| matches!(target.kind, TargetKind::SwitchExpression(_)));
        let before = self.state.take();
        let outer = self.scope.len();
        let mut seen = Vec::new();
        let mut texts = Vec::new();
        let mut has_default = false;
        let mut declarations = Vec::new();
        let mut cases = Vec::new();
        for case in &switch.cases {
            if case.is_default && std::mem::replace(&mut has_default, true) {
                return case.position.semantic("there is already a `default` case");
            }
            let mut labels = Vec::new();
            for label in &case.labels {
                let (value, text) = match enumeration {
                    Some(class) => (self.constant_label(label, class)?, None),
                    None => self.label(label, ty, texts.len())?,
                };
                if seen.contains(&value) || text.as_ref().is_some_and(|text| texts.contains(text)) {
                    return label
                        .position
                        .semantic("there is already a case for this value");
                }
                seen.push(value);
                texts.extend(text);
                labels.push(value);
            }

            // Without arrows, control may also come from the previous case.
            let previous = self.state.take();
            self.state = merge(before.clone(), previous);
            let mut body = Vec::new();
            for statement in &case.body {
                body.extend(self.statement(statement)?);
                if self.has_failed && self.state.is_none() {
                    break;
                }
            }
            if switch.has_arrows {
                self.scope.truncate(outer);
                if self.state.is_some() {
                    self.leave_switch(is_expression, case.position)?;
                    body.push(hir::Statement::Break(id));
                }
            } else {
                hoist(&mut body, &mut declarations);
            }
            cases.push(hir::Case {
                labels,
                is_default: case.is_default,
                body,
            });
        }
        if self.state.is_some()
            && let Some(last) = switch.cases.last()
        {
            self.leave_switch(is_expression, last.position)?;
        }
        if is_expression && !has_default {
            let count = enumeration.map(|class| self.constants(class).count());
            if count != Some(seen.len()) {
                return position.semantic(
                    "a switch expression needs a `default` case, or all constants of an enum",
                );
            }
            cases.push(hir::Case {
                labels: Vec::new(),
                is_default: true,
                body: vec![hir::Statement::Unreachable],
            });
        }
        self.scope.truncate(outer);
        let value = if is_text {
            self.find_text(value, &texts)?
        } else if enumeration.is_some() {
            self.ordinal(ty, value)?
        } else {
            convert(value, ty, JavaType::Int)
        };
        declarations.push(hir::Statement::Switch(hir::Switch { id, value, cases }));
        Ok((declarations, before))
    }

    /// Accounts for control reaching the end of a switch.
    fn leave_switch(&mut self, is_expression: bool, position: Position) -> Result<()> {
        if is_expression {
            return position.semantic("this case of a switch expression can end without a result");
        }
        let state = self.state.take();
        if let Some(target) = self.targets.last_mut() {
            target.at_break = merge(target.at_break.take(), state);
        }
        Ok(())
    }

    /// Lists the names and numbers of an enum's constants.
    fn constants(&self, class: ClassIndex) -> impl Iterator<Item = (&'a str, i32)> {
        let fields = &self.classes.list[class.0].source.fields;
        fields.iter().filter_map(|field| match &field.value {
            Some(Expression {
                kind: ExpressionKind::EnumConstant { name, ordinal, .. },
                ..
            }) => Some((&**name, *ordinal)),
            _ => None,
        })
    }

    /// Checks a case label for a switch on an enum. Returns the number of the constant.
    fn constant_label(&self, label: &Expression, class: ClassIndex) -> Result<Constant> {
        let enumeration = &self.classes.list[class.0].name;
        let ExpressionKind::Name(path) = &label.kind else {
            return label
                .position
                .semantic(format!("case labels must be constants of `{enumeration}`"));
        };
        let [name] = &path[..] else {
            return label
                .position
                .unsupported("case labels that name the enum of a constant");
        };
        match self.constants(class).find(|(other, _)| other == name) {
            Some((_, ordinal)) => Ok(Constant::I32(ordinal)),
            None => label
                .position
                .semantic(format!("enum `{enumeration}` has no constant `{name}`")),
        }
    }

    /// Checks a case label for a switch on values of type `ty`. For strings, returns
    /// the text, and its position among the labels as the value to compare.
    fn label(
        &mut self,
        label: &'a Expression,
        ty: JavaType,
        text_count: usize,
    ) -> Result<(Constant, Option<Vec<u16>>)> {
        // Labels are constant, so no variable matters.
        self.state = self.all_assigned();
        let (from, value) = self.expression(label)?;
        self.state = None;
        let text = string_value(&value);
        if text.is_none() && integer_value(&value).is_none() {
            return label.position.semantic("case labels must be constant");
        }
        let value = assignable(value, from, ty, label.position)?;
        if text.is_some() {
            let index = i32::try_from(text_count).unwrap_or(i32::MAX);
            return Ok((Constant::I32(index), text));
        }
        match constant_value(&convert(value, ty, JavaType::Int)) {
            Some(value) => Ok((value, None)),
            None => label.position.semantic("case labels must be constant"),
        }
    }

    /// Creates an expression for the position of a string among others, or -1.
    fn find_text(&mut self, value: hir::Expression, texts: &[Vec<u16>]) -> Result<hir::Expression> {
        let mut statements = Vec::new();
        let value = self.hold(JavaType::String, value, &mut statements);
        statements.push(self.check_null(&value)?);
        let local = self.new_local("case", JavaType::Int, false);
        let number = |value| {
            expression(
                Type::I32,
                hir::ExpressionKind::Constant(Constant::I32(value)),
            )
        };
        statements.push(hir::Statement::Declare(local, Some(number(-1))));
        for (index, text) in (0..).zip(texts) {
            let types = [JavaType::String; 2];
            let arguments = vec![value.clone(), string(text)];
            let condition = self.library_call("$String", "same", &types, arguments);
            let found = hir::ExpressionKind::Assign(local, Box::new(number(index)));
            statements.push(hir::Statement::If {
                condition,
                then_body: vec![hir::Statement::Expression(expression(Type::I32, found))],
                else_body: Vec::new(),
            });
        }
        let index = Box::new(expression(Type::I32, hir::ExpressionKind::Local(local)));
        let kind = hir::ExpressionKind::Sequence(statements, index);
        Ok(expression(Type::I32, kind))
    }

    fn yield_statement(
        &mut self,
        position: Position,
        value: &'a Expression,
    ) -> Result<Vec<hir::Statement>> {
        let is_expression =
            |target: &JumpTarget<'_>| matches!(target.kind, TargetKind::SwitchExpression(_));
        let Some(index) = self.targets.iter().rposition(is_expression) else {
            return position.semantic("`yield` outside of a switch expression");
        };
        let expected = match &self.targets[index].kind {
            TargetKind::SwitchExpression(results) => results.expected,
            _ => None,
        };
        let (found, value) = match expected {
            Some(Expected::Assignment(ty)) => (None, self.assigned_expression(value, ty)?),
            // A switch within the switch passes the cast on to its own results.
            Some(Expected::Cast(ty)) => match &value.kind {
                ExpressionKind::Switch(switch) => (
                    None,
                    self.switch_expression(value.position, switch, expected)?.1,
                ),
                _ => {
                    let (from, checked) = self.expression(value)?;
                    (None, self.cast(checked, from, ty, value.position)?)
                }
            },
            None => {
                let (ty, value) = self.expression(value)?;
                (Some((ty, integer_value(&value))), value)
            }
        };
        let target = &mut self.targets[index];
        let id = target.id;
        let TargetKind::SwitchExpression(results) = &mut target.kind else {
            return Ok(Vec::new());
        };
        results.found.extend(found);
        let assignment = hir::Expression {
            ty: value.ty,
            location: value.location,
            kind: hir::ExpressionKind::Assign(results.local, Box::new(value)),
        };
        let mut statements = vec![hir::Statement::Expression(assignment)];
        statements.extend(self.leave(Exit::Break(id)));
        Ok(statements)
    }

    /// Checks that no surrounding loop has one of these labels.
    fn check_labels(&self, labels: &[String], position: Position) -> Result<()> {
        let repeated = labels.iter().find(|label| {
            let mut surrounding = self.targets.iter().flat_map(|target| target.labels);
            surrounding.any(|other| other == *label)
        });
        match repeated {
            Some(label) => position.semantic(format!("label `{label}` is already defined")),
            None => Ok(()),
        }
    }

    fn loop_statement(&mut self, statement: &'a Loop) -> Result<Vec<hir::Statement>> {
        self.check_labels(&statement.labels, statement.body.position)?;
        let mut checked = Vec::new();
        for initializer in &statement.initializers {
            checked.extend(self.statement(initializer)?);
        }

        let mut condition = None;
        let mut after = None;
        if !statement.is_condition_last {
            (condition, after) = self.loop_condition(statement.condition.as_ref())?;
            if is_constant(condition.as_ref(), false) {
                return statement.body.position.semantic("unreachable statement");
            }
        }

        let id = self.push_target(&statement.labels, TargetKind::Loop(None));
        let body = self.body(&statement.body)?;
        let (at_break, at_continue) = match self.targets.pop() {
            Some(JumpTarget {
                at_break,
                kind: TargetKind::Loop(at_continue),
                ..
            }) => (at_break, at_continue),
            _ => (None, None),
        };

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

    /// Checks a loop over the elements of an array.
    fn for_each(&mut self, statement: &'a ForEach) -> Result<Vec<hir::Statement>> {
        self.check_labels(&statement.labels, statement.body.position)?;
        let (collection, value) = self.expression(&statement.collection)?;
        let Some(element) = collection.element() else {
            return self.for_each_of(statement, collection, value);
        };
        let mut checked = Vec::new();
        let array = self.hold(collection, value, &mut checked);
        checked.push(self.check_null(&array)?);

        let before = self.state.clone();
        let ty = match &statement.ty {
            Some(ty) => self.resolve(ty)?,
            None => element,
        };
        let variable = self.declare(&statement.name, statement.position, ty, statement.is_final)?;
        self.assign(variable);
        let local = self.new_local("element", element, true);
        let value = expression(element.nir(), hir::ExpressionKind::Local(local));
        let value = self.assignable(value, element, ty, statement.position)?;
        let id = self.push_target(&statement.labels, TargetKind::Loop(None));
        let body = self.body(&statement.body)?;
        let at_break = self.targets.pop().and_then(|target| target.at_break);
        // The array may be empty.
        self.state = merge(before, at_break);

        checked.extend(self.for_each_index(id, &array, |index| {
            let value_read = array_element(array.clone(), index, element);
            let mut statements = vec![
                hir::Statement::Declare(local, Some(value_read)),
                hir::Statement::Declare(variable, Some(value)),
            ];
            statements.extend(body);
            statements
        }));
        Ok(checked)
    }

    /// Checks a loop over the elements of an `Iterable`.
    fn for_each_of(
        &mut self,
        statement: &'a ForEach,
        collection: JavaType,
        value: hir::Expression,
    ) -> Result<Vec<hir::Statement>> {
        let position = statement.collection.position;
        let iterable = self.classes.in_library("Iterable");
        let iterable = iterable.and_then(|class| u32::try_from(class.0).ok());
        let is_object = !matches!(collection, JavaType::Null | JavaType::String);
        let found = iterable
            .filter(|_| is_object)
            .and_then(|class| collection.as_super(class));
        let Some(found) = found else {
            return position.semantic(format!("cannot loop over a value of type {collection}"));
        };
        let element = match found.arguments.first() {
            None => OBJECT,
            Some(JavaType::Wildcard(bound, false) | JavaType::Loose(bound)) => **bound,
            Some(JavaType::Wildcard(_, true)) => OBJECT,
            Some(&ty) => ty,
        };
        let call = |name| (name, &[][..], Given::Values(Vec::new(), Vec::new()));
        let receiver = Receiver::Object(value);
        let ty = JavaType::Class(found);
        let unknown = Context::Unknown;
        let (iterator, value) = self.invoke(position, ty, receiver, call("iterator"), unknown)?;
        let Some(iterator) = iterator else {
            return position.semantic("the iterator is missing");
        };
        let mut checked = Vec::new();
        let object = self.hold(iterator, value, &mut checked);
        let receiver = || Receiver::Object(object.clone());
        let (_, condition) =
            self.invoke(position, iterator, receiver(), call("hasNext"), unknown)?;
        let (next, value) = self.invoke(position, iterator, receiver(), call("next"), unknown)?;
        let from = next.unwrap_or(element);

        let before = self.state.clone();
        let ty = match &statement.ty {
            Some(ty) => self.resolve(ty)?,
            None => element,
        };
        let value = self.assignable(value, from, ty, statement.position)?;
        let variable = self.declare(&statement.name, statement.position, ty, statement.is_final)?;
        self.assign(variable);
        let id = self.push_target(&statement.labels, TargetKind::Loop(None));
        let mut body = vec![hir::Statement::Declare(variable, Some(value))];
        body.extend(self.body(&statement.body)?);
        let at_break = self.targets.pop().and_then(|target| target.at_break);
        // There may be no elements.
        self.state = merge(before, at_break);
        checked.push(hir::Statement::Loop(hir::Loop {
            id,
            condition: Some(condition),
            is_condition_last: false,
            body,
            update: Vec::new(),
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
        let (condition, if_true, if_false) = self.condition(condition)?;
        self.state = if_true;
        let after = if is_constant(Some(&condition), true) {
            None
        } else {
            if_false
        };
        Ok((Some(condition), after))
    }

    /// Checks a boolean expression. Also returns the states after it is true and after
    /// it is false, since each can tell that different variables are assigned.
    pub(crate) fn condition(
        &mut self,
        source: &'a Expression,
    ) -> Result<(hir::Expression, State, State)> {
        let mut checked = match &source.kind {
            ExpressionKind::Binary(op @ (BinaryOp::And | BinaryOp::Or), lhs, rhs) => {
                let is_and = *op == BinaryOp::And;
                let (lhs, lhs_true, lhs_false) = self.condition(lhs)?;
                // The second operand is only evaluated after one result of the first.
                let (evaluated, skipped) = if is_and {
                    (lhs_true, lhs_false)
                } else {
                    (lhs_false, lhs_true)
                };
                self.state = evaluated;
                let (rhs, rhs_true, rhs_false) = self.condition(rhs)?;
                let (lhs, rhs) = (Box::new(lhs), Box::new(rhs));
                if is_and {
                    let value = expression(Type::Bool, hir::ExpressionKind::And(lhs, rhs));
                    (fold(value), rhs_true, merge(skipped, rhs_false))
                } else {
                    let value = expression(Type::Bool, hir::ExpressionKind::Or(lhs, rhs));
                    (fold(value), merge(skipped, rhs_true), rhs_false)
                }
            }
            ExpressionKind::Unary(UnaryOp::Not, operand) => {
                let (operand, if_true, if_false) = self.condition(operand)?;
                let (_, value) = unary(source.position, UnaryOp::Not, JavaType::Boolean, operand)?;
                (value, if_false, if_true)
            }
            ExpressionKind::InstanceOf { value, ty, binding } => {
                let test = self.instance_of(source.position, value, ty, binding.as_ref())?;
                let if_false = self.state.clone();
                if let Some(local) = test.1 {
                    self.assign(local);
                }
                (test.0, self.state.clone(), if_false)
            }
            _ => {
                let value = self.expression(source)?;
                let (ty, value) = self.unbox(value);
                if ty != JavaType::Boolean {
                    return source
                        .position
                        .semantic(format!("a condition must be boolean, not {ty}"));
                }
                (value, self.state.clone(), self.state.clone())
            }
        };
        // Whatever would follow the impossible result never runs.
        if is_constant(Some(&checked.0), true) {
            checked.2 = self.all_assigned();
        } else if is_constant(Some(&checked.0), false) {
            checked.1 = self.all_assigned();
        }
        Ok(checked)
    }

    /// Checks `instanceof`. Returns the variable that is assigned if it is true.
    fn instance_of(
        &mut self,
        position: Position,
        value: &'a Expression,
        name: &'a TypeName,
        binding: Option<&'a Binding>,
    ) -> Result<(hir::Expression, Option<LocalId>)> {
        let (from, value) = self.expression(value)?;
        let to = self.resolve(name)?;
        if !from.can_be(to) {
            return position.semantic(format!("a value of type {from} cannot be a {to}"));
        }
        if !is_testable(from, to) {
            return position.semantic(format!(
                "a value of type {from} cannot safely be tested for {to}"
            ));
        }
        let test = |value| {
            let kind = hir::ExpressionKind::InstanceOf(to.heap_type(), Box::new(value));
            expression(Type::Bool, kind)
        };
        let Some(binding) = binding else {
            return Ok((test(value), None));
        };
        let mut statements = Vec::new();
        let value = self.hold(from, value, &mut statements);
        let local = self.declare(&binding.name, binding.position, to, binding.is_final)?;
        self.mark_pattern_variable(local);
        self.pattern_variables.push(local);
        let converted = Box::new(convert(value.clone(), from, to));
        let assignment = hir::ExpressionKind::Assign(local, converted);
        let assignment = hir::Statement::Expression(expression(to.nir(), assignment));
        let is_true = expression(
            Type::Bool,
            hir::ExpressionKind::Constant(Constant::Bool(true)),
        );
        let assigned = hir::ExpressionKind::Sequence(vec![assignment], Box::new(is_true));
        let both = hir::ExpressionKind::And(
            Box::new(test(value)),
            Box::new(expression(Type::Bool, assigned)),
        );
        let both = Box::new(expression(Type::Bool, both));
        let kind = hir::ExpressionKind::Sequence(statements, both);
        Ok((expression(Type::Bool, kind), Some(local)))
    }

    pub(crate) fn expression_statement(
        &mut self,
        source: &'a Expression,
    ) -> Result<Vec<hir::Statement>> {
        let checked = match &source.kind {
            ExpressionKind::Call {
                qualifier,
                type_arguments: _,
                name,
                arguments,
            } if self.is_standard_output(qualifier, name) => {
                return self.print(source.position, name, arguments);
            }
            ExpressionKind::Call { .. }
            | ExpressionKind::MethodCall { .. }
            | ExpressionKind::SuperCall { .. } => self.call(source)?.1,
            _ => self.expression(source)?.1,
        };
        Ok(vec![hir::Statement::Expression(checked)])
    }
}

/// Whether `instanceof` can tell for a value of type `from` if it is a `to`. Objects do not
/// know their type arguments, so these must follow from what is known already.
fn is_testable(from: JavaType, to: JavaType) -> bool {
    match to {
        JavaType::Variable(_) => from.is_subtype(to),
        JavaType::Class(class) => {
            class.arguments.iter().all(|&ty| ty == JavaType::any())
                || from.is_subtype(to)
                || matches!(from, JavaType::Class(from) if !from.arguments.is_empty()
                && to.as_super(from.index).is_some_and(|found| {
                    JavaType::Class(found).is_subtype(JavaType::Class(from))
                }))
        }
        JavaType::Array(..) => match (from.element(), to.element()) {
            (Some(from), Some(to)) => is_testable(from, to),
            (_, Some(to)) => is_testable(OBJECT, to),
            _ => true,
        },
        _ => true,
    }
}

/// Whether an expression is a constant `bool` of the given value.
fn is_constant(expression: Option<&hir::Expression>, value: bool) -> bool {
    expression.is_some_and(|expression| {
        expression.kind == hir::ExpressionKind::Constant(Constant::Bool(value))
    })
}

/// The type that suits all results of a switch expression.
fn common_type(results: &[(JavaType, Option<i64>)]) -> Option<JavaType> {
    let &(first, _) = results.first()?;
    if results.iter().all(|&(ty, _)| ty == first) {
        return Some(first);
    }
    let primitive: Option<ResultTypes> = results
        .iter()
        .map(|&(ty, value)| Some((ty.primitive()?, value)))
        .collect();
    let is_boolean = |&(ty, _): &(JavaType, Option<i64>)| ty == JavaType::Boolean;
    let results = match &primitive {
        Some(results) if results.iter().all(is_boolean) => return Some(JavaType::Boolean),
        Some(results) if !results.iter().any(is_boolean) => results,
        _ => {
            let mut types = results.iter().map(|&(ty, _)| ty);
            return types.try_fold(JavaType::Null, JavaType::common);
        }
    };
    let contains = |wanted: JavaType| results.iter().any(|&(ty, _)| ty == wanted);
    for ty in [JavaType::Double, JavaType::Float, JavaType::Long] {
        if contains(ty) {
            return Some(ty);
        }
    }
    let suits = |target: JavaType| {
        contains(target)
            && results.iter().all(|&(ty, value)| {
                ty == target
                    || (ty == JavaType::Byte && target == JavaType::Short)
                    || (ty == JavaType::Int && narrows((ty, value), target))
            })
    };
    [JavaType::Char, JavaType::Short, JavaType::Byte]
        .into_iter()
        .find(|&ty| suits(ty))
        .or(Some(JavaType::Int))
}

/// Converts the values that a switch expression assigns to its result variable,
/// using a function that is called for each in textual order. Assignments of the same variable cannot
/// occur within expressions.
fn convert_results(
    statements: &mut [hir::Statement],
    result: LocalId,
    to: JavaType,
    convert: &mut dyn FnMut(hir::Expression) -> hir::Expression,
) {
    for statement in statements {
        match statement {
            hir::Statement::Expression(assignment) => {
                if let hir::ExpressionKind::Assign(local, value) = &mut assignment.kind
                    && *local == result
                {
                    let zero = expression(Type::Bool, hir::ExpressionKind::Local(result));
                    let previous = std::mem::replace(&mut **value, zero);
                    **value = convert(previous);
                    assignment.ty = Some(to.nir());
                }
            }
            hir::Statement::Block(statements) => convert_results(statements, result, to, convert),
            hir::Statement::If {
                then_body,
                else_body,
                ..
            } => {
                convert_results(then_body, result, to, convert);
                convert_results(else_body, result, to, convert);
            }
            hir::Statement::Loop(statement) => {
                convert_results(&mut statement.body, result, to, convert);
            }
            hir::Statement::Switch(switch) => {
                for case in &mut switch.cases {
                    convert_results(&mut case.body, result, to, convert);
                }
            }
            hir::Statement::Try(statement) => {
                convert_results(&mut statement.body, result, to, convert);
                convert_results(&mut statement.handler, result, to, convert);
            }
            hir::Statement::Declare(..)
            | hir::Statement::Throw(_)
            | hir::Statement::Break(_)
            | hir::Statement::Continue(_)
            | hir::Statement::Unreachable
            | hir::Statement::Return(_) => {}
        }
    }
}

/// Moves the declarations of a case in front of the switch, since the variables are
/// visible in later cases even if this one is skipped.
fn hoist(body: &mut Vec<hir::Statement>, declarations: &mut Vec<hir::Statement>) {
    let statements = std::mem::take(body);
    for statement in statements {
        let hir::Statement::Declare(local, value) = statement else {
            body.push(statement);
            continue;
        };
        declarations.push(hir::Statement::Declare(local, None));
        if let Some(value) = value {
            body.push(hir::Statement::Expression(hir::Expression {
                ty: value.ty,
                location: value.location,
                kind: hir::ExpressionKind::Assign(local, Box::new(value)),
            }));
        }
    }
}
