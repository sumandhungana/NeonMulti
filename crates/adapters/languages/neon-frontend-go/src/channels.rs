//! Channels and `select`.
//!
//! The library has a generic structure for channels, and functions for what programs do with them;
//! see `library/channel.go`.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, LocalId};
use neon_nir::{Constant, IntPredicate, Type};

use crate::ast::{self, Communication, Direction};
use crate::check::{Checker, Result, constant};
use crate::error::Position;
use crate::helpers::assign;
use crate::lists::{add, compare, int, local, null, statement};
use crate::types::GoType;
use crate::values::Operand;

/// A case of a `select` whose channel is known.
struct Case {
    element: GoType,
    channel: hir::Expression,
    /// The parts of the value to send, or `None` to receive.
    value: Option<Vec<hir::Expression>>,
    /// The variable for the object that waits, and its type.
    waiter: (LocalId, Type),
}

impl Checker<'_> {
    pub(crate) fn channel_type(
        &mut self,
        position: Position,
        direction: Direction,
        element: GoType,
    ) -> Result<GoType> {
        let ty = self.types.channel_of(element, direction);
        if self.types.channel_pointer(ty).is_none() && !self.types.is_open(element) {
            let generic = self.library_generic("chanOf")?;
            let channel = self.generic_type(position, generic, vec![element])?;
            let pointer = self.types.pointer(channel);
            self.types.set_channel_pointer(ty, pointer);
        }
        Ok(ty)
    }

    /// Calls a function of the library for channels with these elements.
    fn channel_call(
        &mut self,
        position: Position,
        name: &str,
        element: GoType,
        arguments: Vec<hir::Expression>,
    ) -> Result<Vec<Operand>> {
        let (function, call) = self.call_instance(position, name, &[element], arguments)?;
        let types = self.functions[function].results.clone();
        Ok(self.results(position, &types, call))
    }

    fn channel_value(
        &mut self,
        position: Position,
        name: &str,
        element: GoType,
        arguments: Vec<hir::Expression>,
    ) -> Result<Operand> {
        let mut results = self.channel_call(position, name, element, arguments)?;
        match results.pop() {
            Some(result) if results.is_empty() => Ok(result),
            _ => position.semantic("invalid library"),
        }
    }

    fn channel_procedure(
        &mut self,
        position: Position,
        name: &str,
        element: GoType,
        arguments: Vec<hir::Expression>,
    ) -> Result<hir::Statement> {
        let (_, call) = self.call_instance(position, name, &[element], arguments)?;
        Ok(hir::Statement::Expression(call))
    }

    /// Checks a channel that something is received from, and returns the type of its elements.
    fn source(&mut self, source: &ast::Expression) -> Result<(Operand, GoType)> {
        let channel = self.expression(source)?;
        match self.types.channel(channel.ty) {
            Some((_, Direction::Send)) => source
                .position
                .semantic("cannot receive from a send-only channel"),
            Some((element, _)) => Ok((channel, element)),
            None => {
                let ty = self.types.name(channel.ty);
                let message = format!("cannot receive from a value of type {ty}");
                source.position.semantic(message)
            }
        }
    }

    /// Checks `<-channel`. Returns the value, and whether it was sent.
    pub(crate) fn receive(
        &mut self,
        position: Position,
        source: &ast::Expression,
    ) -> Result<Vec<Operand>> {
        let (channel, element) = self.source(source)?;
        let channel = self.parts_of(channel);
        let mut results = self.channel_call(position, "chanReceive", element, channel)?;
        if let Some(is_sent) = results.get_mut(1) {
            is_sent.ty = GoType::UntypedBool;
        }
        Ok(results)
    }

    /// The same as a statement.
    pub(crate) fn receive_statement(
        &mut self,
        position: Position,
        source: &ast::Expression,
    ) -> Result<hir::Statement> {
        let (channel, element) = self.source(source)?;
        let channel = self.parts_of(channel);
        self.channel_procedure(position, "chanReceive", element, channel)
    }

    /// Checks the channel and the value of `channel <- value`.
    fn sent(
        &mut self,
        channel: &ast::Expression,
        value: &ast::Expression,
    ) -> Result<(GoType, Operand, Operand)> {
        let position = channel.position;
        let channel = self.expression(channel)?;
        let element = match self.types.channel(channel.ty) {
            Some((_, Direction::Receive)) => {
                return position.semantic("cannot send to a receive-only channel");
            }
            Some((element, _)) => element,
            None => {
                let ty = self.types.name(channel.ty);
                return position.semantic(format!("cannot send to a value of type {ty}"));
            }
        };
        let value = self.expression(value)?;
        let value = self.assignable(value, element, "send")?;
        Ok((element, channel, value))
    }

    pub(crate) fn send_statement(
        &mut self,
        position: Position,
        channel: &ast::Expression,
        value: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let (element, channel, value) = self.sent(channel, value)?;
        let parts = self.all_parts(vec![channel, value], output).concat();
        output.push(self.channel_procedure(position, "chanSend", element, parts)?);
        Ok(())
    }

    /// Checks `make(channel, size)`.
    pub(crate) fn new_channel(
        &mut self,
        position: Position,
        ty: GoType,
        size: hir::Expression,
    ) -> Result<Operand> {
        let Some((element, _)) = self.types.channel(ty) else {
            return position.semantic("this is not a channel");
        };
        let arguments = vec![size, int(self.types.go_size(element))];
        let channel = self.channel_value(position, "chanNew", element, arguments)?;
        Ok(Operand { ty, ..channel })
    }

    /// Checks `len(channel)` and `cap(channel)`.
    pub(crate) fn channel_size(
        &mut self,
        position: Position,
        channel: Operand,
        element: GoType,
        is_length: bool,
    ) -> Result<Operand> {
        let name = if is_length {
            "chanLength"
        } else {
            "chanCapacity"
        };
        let channel = self.parts_of(channel);
        self.channel_value(position, name, element, channel)
    }

    /// Checks the argument of `close`, and returns the function that does it with its arguments.
    pub(crate) fn close(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
    ) -> Result<(usize, Vec<hir::Expression>)> {
        let [channel] = arguments else {
            return position.semantic("wrong number of arguments in call");
        };
        let channel = self.expression(channel)?;
        let mut known = self.types.channel(channel.ty);
        let can_close = |ty| matches!(self.types.channel(ty), Some((_, direction)) if direction != Direction::Receive);
        if known.is_none() && self.types.all(channel.ty, can_close) {
            // Generic code for channels of several types. It is not compiled, so any will do.
            known = Some((GoType::Int, Direction::Both));
        }
        let element = match known {
            Some((_, Direction::Receive)) => {
                return position.semantic("cannot close a receive-only channel");
            }
            Some((element, _)) => element,
            None => {
                let ty = self.types.name(channel.ty);
                return position.semantic(format!("cannot close a value of type {ty}"));
            }
        };
        let function = self.library_instance("chanClose", &[element])?;
        Ok((function, self.parts_of(channel)))
    }

    /// Runs statements for each value from a channel until it is closed.
    pub(crate) fn range_channel(
        &mut self,
        range: &ast::Range,
        channel: Operand,
        body: &[ast::Statement],
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = channel.position;
        if let Some(second) = range.targets.get(1) {
            let message = "range over a channel permits only one iteration variable";
            return second.position.semantic(message);
        }
        let Some((element, Direction::Both | Direction::Receive)) = self.types.channel(channel.ty)
        else {
            return position.semantic("cannot receive from a send-only channel");
        };
        let channel = self.detach(channel, output);
        let id = self.new_loop();
        self.push_loop(id, label);
        self.frame.scopes.push(std::collections::HashMap::new());
        let mut statements = Vec::new();
        let results = self.channel_call(position, "chanReceive", element, channel)?;
        let mut values = self.known_results(results, &mut statements);
        let is_sent = values.pop().map(crate::values::value_of);
        statements.push(hir::Statement::If {
            condition: is_sent.unwrap_or_else(|| constant(Constant::Bool(false))),
            then_body: Vec::new(),
            else_body: vec![hir::Statement::Break(id)],
        });
        self.bind_range(range, values, "range clause", &mut statements)?;
        statements.push(hir::Statement::Block(self.block(body)?));
        self.frame.scopes.pop();
        self.frame.targets.pop();
        output.push(hir::Statement::Loop(hir::Loop {
            id,
            condition: None,
            is_condition_last: false,
            body: statements,
            update: Vec::new(),
        }));
        Ok(())
    }

    /// Evaluates the results of a call now.
    fn known_results(
        &mut self,
        results: Vec<Operand>,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<Operand> {
        let types: Vec<GoType> = results.iter().map(|result| result.ty).collect();
        let parts = self.all_parts(results, output);
        let results = types.into_iter().zip(parts);
        results.map(|(ty, parts)| self.operand(ty, parts)).collect()
    }

    // `select`

    /// Checks a `select` with cases.
    pub(crate) fn select_statement(
        &mut self,
        position: Position,
        clauses: &[ast::SelectClause],
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut statements = Vec::new();
        // All channels and values are evaluated first, in order.
        let mut cases = Vec::new();
        for clause in clauses {
            cases.push(match &clause.action {
                None => None,
                Some(action) => Some(self.select_case(clause.position, action, &mut statements)?),
            });
        }
        let has_default = cases.iter().any(Option::is_none);
        let chosen = self.choose(position, &cases, has_default, &mut statements)?;

        let id = self.new_loop();
        self.push_switch(id, label);
        let mut output_cases = Vec::new();
        for (index, (clause, case)) in clauses.iter().zip(cases).enumerate() {
            self.frame.scopes.push(std::collections::HashMap::new());
            let mut body = Vec::new();
            let is_default = case.is_none();
            if let (Some(action), Some(case)) = (&clause.action, case) {
                self.run_case(clause.position, action, case, &mut body)?;
            }
            self.statements(&clause.body, &mut body)?;
            self.frame.scopes.pop();
            body.push(hir::Statement::Break(id));
            output_cases.push(hir::Case {
                labels: if is_default {
                    Vec::new()
                } else {
                    vec![Constant::I64(index as i64)]
                },
                is_default,
                body,
            });
        }
        self.frame.targets.pop();
        statements.push(hir::Statement::Switch(hir::Switch {
            id,
            value: chosen,
            cases: output_cases,
        }));
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    fn select_case(
        &mut self,
        position: Position,
        action: &Communication,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Case> {
        let (element, channel, value) = match action {
            Communication::Send(channel, value) => {
                let (element, channel, value) = self.sent(channel, value)?;
                let mut parts = self.all_parts(vec![channel, value], output);
                let value = parts.pop();
                (element, parts.concat(), value)
            }
            Communication::Receive(range) => {
                let (channel, element) = self.source(&range.value)?;
                (element, self.detach(channel, output), None)
            }
        };
        let name = if value.is_some() {
            "chanAwaitSend"
        } else {
            "chanAwaitReceive"
        };
        let function = self.library_instance(name, &[element])?;
        let waiter = self.functions[function].results.first().copied();
        let waiter = waiter.map(|ty| self.types.parts(ty));
        let types = waiter.unwrap_or_default().into_iter();
        let (Some(ty), Some(channel)) = (types.into_iter().next(), channel.into_iter().next())
        else {
            return position.semantic("invalid library");
        };
        let waiter = self.temporary(ty);
        output.push(hir::Statement::Declare(waiter, Some(null(ty))));
        Ok(Case {
            element,
            channel,
            value,
            waiter: (waiter, ty),
        })
    }

    /// Finds out which case runs, and waits if none can and there is no default. Returns its
    /// position, or -1 for the default.
    fn choose(
        &mut self,
        position: Position,
        cases: &[Option<Case>],
        has_default: bool,
        output: &mut Vec<hir::Statement>,
    ) -> Result<hir::Expression> {
        let [chosen, ready] = [-1, 0].map(|value| {
            let id = self.temporary(Type::I64);
            output.push(hir::Statement::Declare(id, Some(int(value))));
            id
        });
        let known = || {
            let cases = cases.iter().enumerate();
            cases.filter_map(|(index, case)| Some((index as i64, case.as_ref()?)))
        };
        let can_run = |checker: &mut Self, case: &Case| -> Result<hir::Expression> {
            let name = if case.value.is_some() {
                "chanCanSend"
            } else {
                "chanCanReceive"
            };
            let channel = vec![case.channel.clone()];
            let value = checker.channel_value(position, name, case.element, channel)?;
            Ok(crate::values::value_of(value))
        };
        let change = |id, by| assign(id, add(local(id, Type::I64), int(by)));
        for (_, case) in known() {
            output.push(hir::Statement::If {
                condition: can_run(self, case)?,
                then_body: vec![change(ready, 1)],
                else_body: Vec::new(),
            });
        }
        // Each of those that can run is as likely as the others.
        let random = self.library_function("chanRandom")?;
        let random = self.invoke(position, random, vec![local(ready, Type::I64)]);
        let mut pick = vec![assign(ready, random)];
        for (index, case) in known() {
            pick.push(hir::Statement::If {
                condition: can_run(self, case)?,
                then_body: vec![
                    hir::Statement::If {
                        condition: compare(IntPredicate::Eq, local(ready, Type::I64), int(0)),
                        then_body: vec![assign(chosen, int(index))],
                        else_body: Vec::new(),
                    },
                    change(ready, -1),
                ],
                else_body: Vec::new(),
            });
        }
        let mut wait = Vec::new();
        if !has_default {
            let choice = self.library_function("chanNewChoice")?;
            let choice = self.invoke(position, choice, Vec::new());
            let choice = self.keep(choice, &mut wait);
            for (index, case) in known() {
                let mut arguments = vec![case.channel.clone(), choice.clone(), int(index)];
                let name = if let Some(value) = &case.value {
                    arguments.extend(value.iter().cloned());
                    "chanAwaitSend"
                } else {
                    "chanAwaitReceive"
                };
                let (_, waiter) = self.call_instance(position, name, &[case.element], arguments)?;
                wait.push(assign(case.waiter.0, waiter));
            }
            let choose = self.library_function("chanChoose")?;
            wait.push(assign(chosen, self.invoke(position, choose, vec![choice])));
            for (_, case) in known() {
                let name = if case.value.is_some() {
                    "chanCancelSend"
                } else {
                    "chanCancelReceive"
                };
                let arguments = vec![case.channel.clone(), local(case.waiter.0, case.waiter.1)];
                wait.push(self.channel_procedure(position, name, case.element, arguments)?);
            }
        }
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Ne, local(ready, Type::I64), int(0)),
            then_body: pick,
            else_body: wait,
        });
        Ok(local(chosen, Type::I64))
    }

    /// Sends or receives, and gives the variables of a case their values.
    fn run_case(
        &mut self,
        position: Position,
        action: &Communication,
        case: Case,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut arguments = vec![case.channel, local(case.waiter.0, case.waiter.1)];
        let Communication::Receive(range) = action else {
            arguments.extend(case.value.unwrap_or_default());
            let send =
                self.channel_procedure(position, "chanSelectSend", case.element, arguments)?;
            output.push(send);
            return Ok(());
        };
        let results = self.channel_call(position, "chanSelectReceive", case.element, arguments)?;
        let mut values = self.known_results(results, output);
        if let (Some(is_sent), false) = (values.get_mut(1), range.is_definition) {
            is_sent.ty = GoType::UntypedBool;
        }
        if range.targets.is_empty() {
            return Ok(());
        }
        self.bind_range(range, values, "assignment", output)
    }

    // Functions that the library asks for

    /// The code of `currentGoroutine`.
    pub(crate) fn current_goroutine() -> Vec<hir::Statement> {
        let number = ExpressionKind::RuntimeCall(&runtime::GO_CURRENT, Vec::new());
        let number = crate::lists::make(Type::I64, number);
        vec![hir::Statement::Return(Some(number))]
    }

    /// The code of `wakeGoroutine`.
    pub(crate) fn wake_goroutine(&mut self) -> Vec<hir::Statement> {
        let number = local(self.temporary(Type::I64), Type::I64);
        let wake = ExpressionKind::RuntimeCall(&runtime::GO_WAKE, vec![number]);
        vec![statement(wake)]
    }
}
