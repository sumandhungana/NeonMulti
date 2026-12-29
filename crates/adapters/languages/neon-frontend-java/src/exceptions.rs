//! Checks `throw` and `try`, which exceptions code can throw, and how jumps pass through
//! `finally`.

use neon_hir::{self as hir, LocalId, LoopId};
use neon_nir::{Constant, Type};

use crate::ast::{Catch, Expression, ExpressionKind, Statement, Try};
use crate::check::{MethodChecker, Name, Result};
use crate::classes::ClassIndex;
use crate::error::Position;
use crate::statements::{JumpTarget, State, TargetKind, merge};
use crate::types::JavaType;
use crate::values::{as_type, constant, convert, expression};

/// A checked exception that code can throw.
#[derive(Clone, Copy)]
pub(crate) struct Thrown {
    pub(crate) ty: JavaType,
    /// The class of the type, or the bound of a variable.
    class: ClassIndex,
    position: Position,
}

/// A way to leave a statement other than reaching its end.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    /// With the variable that holds the result, if there is one.
    Return(Option<LocalId>),
    Break(LoopId),
    Continue(LoopId),
}

/// The number that stands for an exception when `finally` begins. 0 stands for reaching
/// the end, and larger numbers for the exits.
const EXCEPTION: i32 = 1;

fn number(value: i32) -> hir::Expression {
    constant(Constant::I32(value))
}

fn assign(local: LocalId, value: hir::Expression) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: value.ty,
        kind: hir::ExpressionKind::Assign(local, Box::new(value)),
        location: None,
    })
}

/// Creates statements that `Break(id)` can leave.
fn breakable(id: LoopId, body: Vec<hir::Statement>) -> hir::Statement {
    hir::Statement::Switch(hir::Switch {
        id,
        value: number(0),
        cases: vec![hir::Case {
            labels: Vec::new(),
            is_default: true,
            body,
        }],
    })
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    /// Records that code at a position can throw exceptions.
    pub(crate) fn throws(&mut self, types: &[JavaType], position: Position) {
        for &ty in types {
            if let Some(class) = self.classes.checked_exception(ty) {
                self.thrown.push(Thrown {
                    ty,
                    class,
                    position,
                });
            }
        }
    }

    /// Checks that all checked exceptions are declared.
    pub(crate) fn check_thrown(&self, declared: &[JavaType]) -> Result<()> {
        let is_declared = |thrown: &Thrown| {
            let mut declared = declared.iter();
            declared.any(|&ty| thrown.ty.is_subtype(ty))
        };
        match self.thrown.iter().find(|thrown| !is_declared(thrown)) {
            // The authors of libraries have compiled them.
            Some(thrown)
                if !self.classes.list[self.class.0].is_library
                    && !self.classes.is_dependency(self.class) =>
            {
                thrown.position.semantic(format!(
                    "the exception `{}` must be caught or declared with `throws`",
                    thrown.ty
                ))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn throw_statement(&mut self, value: &'a Expression) -> Result<Vec<hir::Statement>> {
        // An exception that was caught and not replaced can only be one of those that the
        // `try` could throw, whatever the type of the variable.
        let caught = match &value.kind {
            ExpressionKind::Name(path) => match (&path[..], self.visible(&path[0])) {
                ([_], Some(Name::Local(local))) => self.caught.get(&local).cloned(),
                _ => None,
            },
            _ => None,
        };
        let position = value.position;
        let is_new = matches!(value.kind, ExpressionKind::New(..));
        let (ty, value) = self.expression(value)?;
        let throwable = self.classes.throwable();
        if !ty.widens_to(throwable) {
            return position.semantic(format!("cannot throw a value of type {ty}"));
        }
        match (caught, ty) {
            (Some(types), _) => self.throws(&types, position),
            (None, ty) => self.throws(&[ty], position),
        }
        let mut statements = Vec::new();
        let value = self.hold(throwable, convert(value, ty, throwable), &mut statements);
        if !is_new {
            statements.push(self.check_null(&value)?);
        }
        statements.push(hir::Statement::Throw(value));
        self.state = None;
        Ok(statements)
    }

    /// The state when an exception may have interrupted statements, given the one before
    /// them and how many final variables had been assigned by then.
    fn interrupted(&self, before: &State, assigned: usize) -> State {
        let mut state = before.clone();
        if let Some(state) = &mut state {
            for local in &self.assigned_blanks[assigned..] {
                if let Some(is_unassigned) = state.get_mut(local.0) {
                    *is_unassigned = false;
                }
            }
        }
        state
    }

    /// The state after a `finally` block that ends with `after`, if it was entered with
    /// `before`.
    fn finished(&self, before: State, after: &State) -> State {
        let (mut state, after) = (before?, after.as_ref()?);
        state.resize(state.len().max(after.len()), false);
        for (index, is_certain) in state.iter_mut().enumerate() {
            let is_after = after.get(index).copied().unwrap_or(false);
            let mut blanks = self.blanks.iter();
            // For these variables, the state is whether they are certainly not assigned.
            if blanks.any(|blank| blank.unassigned.0 == index) {
                *is_certain &= is_after;
            } else {
                *is_certain |= is_after;
            }
        }
        Some(state)
    }

    pub(crate) fn try_statement(&mut self, source: &'a Try) -> Result<Vec<hir::Statement>> {
        let Some(finally) = &source.finally else {
            return self.catching(&source.body, &source.catches);
        };
        let throwable = self.classes.throwable();
        let action = self.new_local("action", JavaType::Int, false);
        let exception = self.new_local("exception", throwable, false);
        let caught = self.new_local("caught", throwable, true);
        let (before, assigned) = (self.state.clone(), self.assigned_blanks.len());
        let first_thrown = self.thrown.len();

        let exits = Vec::new();
        let id = self.push_target(&[], TargetKind::Finally { action, exits });
        let body = self.catching(&source.body, &source.catches)?;
        let exits = match self.targets.pop() {
            Some(JumpTarget {
                kind: TargetKind::Finally { exits, .. },
                ..
            }) => exits,
            _ => Vec::new(),
        };
        let at_end = self.state.take();
        let last_thrown = self.thrown.len();
        self.state = self.interrupted(&before, assigned);
        let finally = self.block(finally)?;
        let after = self.state.take();

        let mut statements = vec![
            hir::Statement::Declare(action, Some(number(0))),
            hir::Statement::Declare(exception, None),
        ];
        // The variable for results belongs to the outermost `finally`.
        let result = exits.iter().find_map(|(exit, _)| match exit {
            Exit::Return(result) => *result,
            _ => None,
        });
        if let Some(result) = result.filter(|_| !self.is_in_finally(0)) {
            statements.push(hir::Statement::Declare(result, None));
        }
        let local = |local| expression(throwable.nir(), hir::ExpressionKind::Local(local));
        let protected = hir::Statement::Try(Box::new(hir::Try {
            body,
            exception: caught,
            handler: vec![
                assign(exception, local(caught)),
                assign(action, number(EXCEPTION)),
            ],
        }));
        statements.push(breakable(id, vec![protected]));
        statements.push(hir::Statement::Block(finally));
        if after.is_none() {
            // It replaces whatever happened before.
            self.thrown.drain(first_thrown..last_thrown);
            return Ok(statements);
        }

        let mut cases = vec![hir::Case {
            labels: vec![Constant::I32(EXCEPTION)],
            is_default: false,
            body: vec![hir::Statement::Throw(local(exception))],
        }];
        for (label, (exit, state)) in (EXCEPTION + 1..).zip(exits) {
            self.state = self.finished(state, &after);
            cases.push(hir::Case {
                labels: vec![Constant::I32(label)],
                is_default: false,
                body: self.leave(exit),
            });
        }
        self.state = self.finished(at_end, &after);
        if self.state.is_none() {
            cases.push(hir::Case {
                labels: Vec::new(),
                is_default: true,
                body: vec![hir::Statement::Unreachable],
            });
        }
        statements.push(hir::Statement::Switch(hir::Switch {
            id: self.new_target_id(),
            value: expression(Type::I32, hir::ExpressionKind::Local(action)),
            cases,
        }));
        Ok(statements)
    }

    /// Whether a `finally` belongs to one of the jump targets from an index on.
    pub(crate) fn is_in_finally(&self, first: usize) -> bool {
        let mut targets = self.targets[first..].iter();
        targets.any(|target| matches!(target.kind, TargetKind::Finally { .. }))
    }

    /// Leaves statements, running every `finally` on the way first.
    pub(crate) fn leave(&mut self, exit: Exit) -> Vec<hir::Statement> {
        let state = self.state.take();
        let destination = match exit {
            Exit::Return(_) => None,
            Exit::Break(id) | Exit::Continue(id) => {
                self.targets.iter().position(|target| target.id == id)
            }
        };
        let inner = destination.map_or(0, |index| index + 1);
        for target in self.targets[inner..].iter_mut().rev() {
            let TargetKind::Finally { action, exits } = &mut target.kind else {
                continue;
            };
            let index = match exits.iter().position(|(other, _)| *other == exit) {
                Some(index) => {
                    exits[index].1 = merge(exits[index].1.take(), state);
                    index
                }
                None => {
                    exits.push((exit, state));
                    exits.len() - 1
                }
            };
            let label = i32::try_from(index).map_or(i32::MAX, |index| EXCEPTION + 1 + index);
            return vec![
                assign(*action, number(label)),
                hir::Statement::Break(target.id),
            ];
        }
        let target = destination.map(|index| &mut self.targets[index]);
        vec![match exit {
            Exit::Return(result) => {
                let result = result.map(|local| {
                    let ty = self.locals[local.0].ty;
                    expression(ty.nir(), hir::ExpressionKind::Local(local))
                });
                hir::Statement::Return(result)
            }
            Exit::Break(id) => {
                if let Some(target) = target {
                    target.at_break = merge(target.at_break.take(), state);
                }
                hir::Statement::Break(id)
            }
            Exit::Continue(id) => {
                if let Some(JumpTarget {
                    kind: TargetKind::Loop(at_continue),
                    ..
                }) = target
                {
                    *at_continue = merge(at_continue.take(), state);
                }
                hir::Statement::Continue(id)
            }
        }]
    }

    /// Checks the statements of a `try` with its `catch` clauses.
    fn catching(
        &mut self,
        body: &'a [Statement],
        catches: &'a [Catch],
    ) -> Result<Vec<hir::Statement>> {
        if catches.is_empty() {
            return self.block(body);
        }
        let throwable = self.classes.throwable();
        let (before, assigned) = (self.state.clone(), self.assigned_blanks.len());
        let first_thrown = self.thrown.len();
        let body = self.block(body)?;
        let mut end = self.state.take();
        let thrown = self.thrown.split_off(first_thrown);
        let before = self.interrupted(&before, assigned);

        let exception = self.new_local("exception", throwable, true);
        let value = expression(throwable.nir(), hir::ExpressionKind::Local(exception));
        let id = self.new_target_id();
        let mut handler = Vec::new();
        let mut caught = Vec::new();
        for catch in catches {
            let classes = self.caught_classes(catch, &caught, &thrown)?;
            let is_subclass = |class, other: &ClassIndex| self.classes.is_subclass(class, *other);
            let mut possible = Vec::new();
            for thrown in &thrown {
                if caught.iter().any(|other| is_subclass(thrown.class, other)) {
                    continue;
                }
                for class in &classes {
                    if is_subclass(thrown.class, class) {
                        possible.push(thrown.ty);
                    } else if is_subclass(*class, &thrown.class) {
                        possible.push(self.classes.class_type(*class));
                    }
                }
            }
            let conditions = classes.iter().map(|&class| {
                let ty = self.classes.class_type(class).heap_type();
                let kind = hir::ExpressionKind::InstanceOf(ty, Box::new(value.clone()));
                expression(Type::Bool, kind)
            });
            let condition = conditions.reduce(|left, right| {
                let kind = hir::ExpressionKind::Or(Box::new(left), Box::new(right));
                expression(Type::Bool, kind)
            });

            let ty = self.classes.class_type(self.common_class(&classes));
            self.state.clone_from(&before);
            let outer = self.scope.len();
            let is_final = catch.is_final || classes.len() > 1;
            let local = self.declare(&catch.name, catch.position, ty, is_final)?;
            self.assign(local);
            self.caught.insert(local, possible);
            let mut then_body = vec![hir::Statement::Declare(
                local,
                Some(as_type(value.clone(), ty)),
            )];
            then_body.extend(self.block(&catch.body)?);
            then_body.push(hir::Statement::Break(id));
            self.scope.truncate(outer);
            end = merge(end, self.state.take());
            if let Some(condition) = condition {
                handler.push(hir::Statement::If {
                    condition,
                    then_body,
                    else_body: Vec::new(),
                });
            }
            caught.extend(classes);
        }
        handler.push(hir::Statement::Throw(value));
        let is_caught = |thrown: &Thrown| {
            let mut caught = caught.iter();
            caught.any(|&class| self.classes.is_subclass(thrown.class, class))
        };
        let rest: Vec<_> = thrown
            .into_iter()
            .filter(|thrown| !is_caught(thrown))
            .collect();
        self.thrown.extend(rest);
        self.state = end;
        Ok(vec![hir::Statement::Try(Box::new(hir::Try {
            body,
            exception,
            handler: vec![breakable(id, handler)],
        }))])
    }

    /// Checks the types of a `catch` clause, given those that earlier ones catch and what
    /// the `try` can throw.
    fn caught_classes(
        &self,
        catch: &Catch,
        caught: &[ClassIndex],
        thrown: &[Thrown],
    ) -> Result<Vec<ClassIndex>> {
        let is_related = |class, other| {
            self.classes.is_subclass(class, other) || self.classes.is_subclass(other, class)
        };
        let mut classes: Vec<ClassIndex> = Vec::new();
        for name in &catch.types {
            let position = name.position;
            let ty = self.resolve(name)?;
            let class = match ty {
                JavaType::Class(class) if ty.widens_to(self.classes.throwable()) => {
                    ClassIndex(class.index as usize)
                }
                _ => return position.semantic(format!("cannot catch values of type {ty}")),
            };
            let mut earlier = caught.iter();
            if earlier.any(|&other| self.classes.is_subclass(class, other)) {
                return position.semantic(format!("`{ty}` is already caught"));
            }
            if classes.iter().any(|&other| is_related(class, other)) {
                return position.semantic(format!(
                    "`{ty}` is related to another alternative of this `catch`"
                ));
            }
            // `Exception` also has subclasses that need not be declared.
            let is_specific = self.classes.is_checked_exception(class)
                && Some(class) != self.classes.in_library("Exception")
                && Some(class) != self.classes.in_library("Throwable");
            let is_checked = is_specific && !self.classes.is_dependency(self.class);
            if is_checked && !thrown.iter().any(|other| is_related(class, other.class)) {
                return position
                    .semantic(format!("`{ty}` is never thrown in the body of this `try`"));
            }
            classes.push(class);
        }
        Ok(classes)
    }

    /// The most specific class that all of several extend.
    fn common_class(&self, classes: &[ClassIndex]) -> ClassIndex {
        let mut common = classes[0];
        while let Some(superclass) = self.classes.list[common.0].superclass {
            let mut classes = classes.iter();
            if classes.all(|&class| self.classes.is_subclass(class, common)) {
                break;
            }
            common = superclass;
        }
        common
    }
}
