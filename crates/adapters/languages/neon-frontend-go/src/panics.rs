//! `panic`, `recover` and `defer`.
//!
//! Only programs that use `defer` can do something after a panic. In those, panics are exceptions
//! of HIR. Others end right away, without checks after each call.
//!
//! A function with `defer` keeps a list of the calls. Its statements are in a `Try`, and every
//! `return` leads to its end, where the calls run. The results are variables until then.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex, GlobalIndex, LocalId, LoopId};
use neon_nir::{Constant, HeapTypeId, Type};

use crate::ast;
use crate::check::{Builtin, Checker, Entity, Result, constant, location};
use crate::error::Position;
use crate::functions::Callable;
use crate::helpers::{Helper, assign};
use crate::lists::{int, local, make, null, statement};
use crate::places::Place;
use crate::statements::{runtime_call, text_arguments};
use crate::types::{GoType, Signature};
use crate::values::Operand;

/// What a panic needs that `defer` can handle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Panics {
    text: usize,
    bounds: usize,
    make: usize,
    /// The array of bytes for messages.
    bytes: HeapTypeId,
    /// The object of a panic.
    pub(crate) record: HeapTypeId,
    /// The panic that the next deferred function can recover from.
    pub(crate) current: GlobalIndex,
}

/// What a function with `defer` needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Deferring {
    /// The list of calls.
    list: LocalId,
    /// Leaving this runs them.
    end: LoopId,
}

impl Checker<'_> {
    /// Prepares panics that are exceptions.
    pub(crate) fn enable_panics(&mut self) -> Result<()> {
        let record = self.record_type()?;
        let Type::Ref(object) = self.types.pointer_type(record) else {
            return Position::LIBRARY.semantic("invalid library");
        };
        let current = GlobalIndex(self.globals.len());
        self.globals.push(hir::Global {
            name: "<current panic>".to_owned(),
            initial: Constant::NullRef(object),
        });
        self.panics = Some(Panics {
            text: self.library_function("panicText")?,
            bounds: self.library_function("panicBounds")?,
            make: self.library_function("checkMake")?,
            bytes: self.types.array_of(GoType::Uint8),
            record: object,
            current,
        });
        Ok(())
    }

    fn record_type(&mut self) -> Result<GoType> {
        self.library_type("panicRecord")
    }

    /// Ends the program or function with a message.
    pub(crate) fn panic_with(&self, position: Position, message: &str) -> Vec<hir::Statement> {
        let call = match self.panics {
            Some(panics) => {
                let text = message.as_bytes().to_vec();
                let array = ExpressionKind::DataArray(panics.bytes, text);
                let array = make(Type::Ref(panics.bytes), array);
                let arguments = vec![array, int(0), int(message.len() as i64)];
                library_call(position, panics.text, arguments)
            }
            None => runtime_call(
                position,
                &runtime::GO_PANIC,
                text_arguments(message.as_bytes()),
            ),
        };
        vec![call, hir::Statement::Unreachable]
    }

    /// The same for a wrong index. The arguments are those of the runtime's `GO_BOUNDS`.
    pub(crate) fn panic_bounds(
        &self,
        position: Position,
        arguments: Vec<hir::Expression>,
    ) -> Vec<hir::Statement> {
        let call = match self.panics {
            Some(panics) => library_call(position, panics.bounds, arguments),
            None => runtime_call(position, &runtime::GO_BOUNDS, arguments),
        };
        vec![call, hir::Statement::Unreachable]
    }

    /// Checks the length, capacity and size of elements for `make`.
    pub(crate) fn check_make(
        &self,
        position: Position,
        arguments: Vec<hir::Expression>,
    ) -> hir::Statement {
        match self.panics {
            Some(panics) => library_call(position, panics.make, arguments),
            None => runtime_call(position, &runtime::GO_CHECK_MAKE, arguments),
        }
    }

    // Statements

    /// Checks `panic(value)`.
    pub(crate) fn panic_statement(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let parts = self.panic_argument(position, arguments)?;
        let call = self.call_library(position, "panicValue", parts)?;
        output.push(call);
        output.push(hir::Statement::Unreachable);
        Ok(())
    }

    fn panic_argument(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
    ) -> Result<Vec<hir::Expression>> {
        let [argument] = arguments else {
            return position.semantic("wrong number of arguments in call");
        };
        let value = self.expression(argument)?;
        let any = self.types.any();
        let value = self.assignable(value, any, "argument to panic")?;
        Ok(self.parts_of(value))
    }

    /// Checks `recover()`.
    pub(crate) fn recover(&mut self, position: Position) -> Result<Operand> {
        let any = self.types.any();
        let Some(panics) = self.panics else {
            let parts = self.zero(any);
            return Ok(self.operand_at(position, any, parts));
        };
        let ty = Type::Ref(panics.record);
        let id = match self.frame.recovery {
            Some(id) => id,
            None => {
                let id = self.temporary(ty);
                self.recovering.insert(self.frame.function);
                *self.frame.recovery.insert(id)
            }
        };
        let function = self.library_function("recovered")?;
        let call = self.invoke(position, function, vec![local(id, ty)]);
        let mut results = self.results(position, &[any], call);
        match results.pop() {
            Some(result) => Ok(result),
            None => position.semantic("invalid library"),
        }
    }

    /// The statement at the start of a function that uses `recover`. Functions that it calls must
    /// not find the panic.
    pub(crate) fn begin_recovery(&self) -> Option<hir::Statement> {
        let (panics, id) = (self.panics?, self.frame.recovery?);
        let ty = Type::Ref(panics.record);
        let take = ExpressionKind::ExchangeGlobal(panics.current, Box::new(null(ty)));
        Some(hir::Statement::Declare(id, Some(make(ty, take))))
    }

    /// Hides a panic from a function that does not use `recover`.
    pub(crate) fn hide_panic(&self) -> Option<hir::Statement> {
        let panics = self.panics?;
        let ty = Type::Ref(panics.record);
        let kind = ExpressionKind::AssignGlobal(panics.current, Box::new(null(ty)));
        Some(hir::Statement::Expression(make(ty, kind)))
    }

    /// Checks `defer call`. The function and its arguments are evaluated now.
    pub(crate) fn defer_statement(
        &mut self,
        call: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = call.position;
        let Some(deferring) = self.frame.deferring else {
            return position.semantic("defer outside of a function");
        };
        let Some(function) = self.later_call("defer", call, output)? else {
            return Ok(());
        };
        let push = self.library_function("pushDeferred")?;
        let list_type = self.list_type()?;
        let arguments = vec![local(deferring.list, list_type), function];
        let list = self.invoke(position, push, arguments);
        output.push(assign(deferring.list, list));
        Ok(())
    }

    /// Checks the call after `defer` or `go`, and evaluates everything that it needs. Returns a
    /// function without parameters that does the rest, or `None` if there is nothing to do.
    pub(crate) fn later_call(
        &mut self,
        keyword: &str,
        call: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Option<hir::Expression>> {
        let position = call.position;
        let ast::ExpressionKind::Call(callee, arguments, is_spread) = &call.kind else {
            return position.semantic(format!("expression in {keyword} must be function call"));
        };
        let mut name = &**callee;
        while let ast::ExpressionKind::Group(inner) = &name.kind {
            name = inner;
        }
        let builtin = match &name.kind {
            ast::ExpressionKind::Name(name) => match self.lookup(name) {
                Some(Entity::Builtin(builtin)) => Some(builtin),
                _ => None,
            },
            _ => None,
        };
        let (function, result, parts) = match builtin {
            Some(Builtin::Panic) => {
                let parts = self.panic_argument(position, arguments)?;
                (self.library_function("panicValue")?, None, parts)
            }
            // It is not called by a deferred function, so it does nothing.
            Some(Builtin::Recover) if arguments.is_empty() => return Ok(None),
            Some(Builtin::Close) => {
                let (function, parts) = self.close(position, arguments)?;
                (function, None, parts)
            }
            Some(Builtin::Copy | Builtin::Delete | Builtin::Clear) => {
                let feature = format!("`copy`, `delete` and `clear` with `{keyword}`");
                return position.unsupported(feature);
            }
            Some(_) => {
                let message = format!("{keyword} discards the result of this function");
                return position.semantic(message);
            }
            None => {
                let prepared = self.prepare_call(position, callee, arguments, *is_spread)?;
                let Some(prepared) = prepared else {
                    let message = format!("{keyword} needs a function call, not a conversion");
                    return position.semantic(message);
                };
                let result = prepared.results.first();
                let result = result.map(|&result| self.types.parts(result)[0]);
                (prepared.function, result, prepared.parts)
            }
        };
        // All parts are evaluated in order. Later changes of variables do not matter.
        let parts: Vec<_> = parts
            .into_iter()
            .map(|part| self.keep(part, output))
            .collect();
        let ty = self.types.function(Signature::default());
        let is_function = builtin.is_none()
            && parts.len() == 1
            && self.helper(Helper::Call(ty)) == FunctionIndex(function);
        let function = if is_function {
            parts[0].clone()
        } else {
            self.deferred.push((function, result));
            let callable = Callable::Deferred(self.deferred.len() - 1);
            self.callable(ty, callable, parts, output)
        };
        Ok(Some(function))
    }

    // Goroutines

    /// Checks `go call`.
    pub(crate) fn go_statement(
        &mut self,
        call: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        if let Some(function) = self.later_call("go", call, output)? {
            let start = self.library_function("goStatement")?;
            output.push(library_call(call.position, start, vec![function]));
        }
        Ok(())
    }

    /// Returns what programs with goroutines need.
    pub(crate) fn goroutine_functions(&mut self) -> Result<hir::Threads> {
        let main = FunctionIndex(self.library_function("goroutineMain")?);
        let entry = self.start_function("<goroutine>", &[main])?;
        Ok(hir::Threads {
            entry: entry.first().copied().unwrap_or(main),
            pause: FunctionIndex(self.library_function("pauseGoroutine")?),
        })
    }

    fn list_type(&mut self) -> Result<Type> {
        let ty = self.library_type("deferredCall")?;
        Ok(self.types.pointer_type(ty))
    }

    // Functions with `defer`

    /// Begins a function with `defer`. Results without names get variables as well.
    pub(crate) fn begin_deferring(&mut self, output: &mut Vec<hir::Statement>) -> Result<()> {
        let list_type = self.list_type()?;
        let list = self.temporary(list_type);
        output.push(hir::Statement::Declare(list, Some(null(list_type))));
        let end = self.new_loop();
        self.frame.deferring = Some(Deferring { list, end });
        if self.frame.result_variables.is_empty() {
            for ty in self.frame.results.clone() {
                let zero = self.zero(ty);
                let id = self.locals("result", ty);
                crate::check::declare_parts(id, zero, output);
                self.frame.hidden_results.push(Entity::Variable(id, ty));
            }
        }
        Ok(())
    }

    fn result_places(&mut self) -> Vec<Place> {
        let named = self.frame.result_variables.iter().map(|(_, entity)| entity);
        let entities: Vec<Entity> = named.chain(&self.frame.hidden_results).cloned().collect();
        let places = entities.into_iter().filter_map(|entity| match entity {
            Entity::Boxed(id, ty) => Some(self.boxed_place(id, ty)),
            Entity::Variable(id, ty) => Some(Place::Variable(id, ty)),
            _ => None,
        });
        places.collect()
    }

    /// Stores results and goes to the end of a function with `defer`.
    pub(crate) fn leave_deferring(
        &mut self,
        deferring: Deferring,
        values: Option<Vec<Vec<hir::Expression>>>,
        output: &mut Vec<hir::Statement>,
    ) {
        if let Some(values) = values {
            for (place, parts) in self.result_places().into_iter().zip(values) {
                self.store(place, parts, output);
            }
        }
        output.push(hir::Statement::Break(deferring.end));
    }

    /// Runs the deferred calls after the statements of a function, and returns the results.
    pub(crate) fn end_deferring(
        &mut self,
        mut body: Vec<hir::Statement>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let (Some(deferring), Some(panics)) = (self.frame.deferring, self.panics) else {
            output.append(&mut body);
            return Ok(());
        };
        let record = Type::Ref(panics.record);
        let pending = self.temporary(record);
        output.push(hir::Statement::Declare(pending, Some(null(record))));
        let exception = self.temporary(record);
        let handler = vec![assign(pending, local(exception, record))];
        let leave = hir::Statement::Break(deferring.end);
        let attempt = hir::Statement::Try(Box::new(hir::Try {
            body,
            exception,
            handler,
        }));
        output.push(hir::Statement::Switch(hir::Switch {
            id: deferring.end,
            value: constant(Constant::I32(0)),
            cases: vec![hir::Case {
                labels: Vec::new(),
                is_default: true,
                body: vec![attempt, leave],
            }],
        }));
        let run = self.library_function("runDeferred")?;
        let list_type = self.list_type()?;
        let arguments = vec![local(deferring.list, list_type), local(pending, record)];
        let rest = self.invoke(Position::LIBRARY, run, arguments);
        output.push(assign(pending, rest));
        output.push(hir::Statement::If {
            condition: crate::lists::compare(
                neon_nir::IntPredicate::Ne,
                local(pending, record),
                null(record),
            ),
            then_body: vec![hir::Statement::Throw(local(pending, record))],
            else_body: Vec::new(),
        });
        let mut parts = Vec::new();
        for place in self.result_places() {
            let value = self.load(&place, output);
            parts.extend(self.detach(value, output));
        }
        self.return_parts(parts, output);
        Ok(())
    }

    // Functions that the library asks for

    /// Throws a panic, or reports it and ends the program.
    pub(crate) fn throw_record(&mut self, record: hir::Expression) -> Vec<hir::Statement> {
        if self.panics.is_some() {
            return vec![hir::Statement::Throw(record)];
        }
        let report = self.call_library(Position::LIBRARY, "reportPanic", vec![record]);
        report
            .into_iter()
            .chain([hir::Statement::Unreachable])
            .collect()
    }

    /// Runs a deferred function and returns the panic that it ends with.
    pub(crate) fn call_deferred(
        &mut self,
        function: hir::Expression,
        record: hir::Expression,
    ) -> Vec<hir::Statement> {
        let Some(panics) = self.panics else {
            return vec![hir::Statement::Unreachable];
        };
        let ty = Type::Ref(panics.record);
        let show = ExpressionKind::AssignGlobal(panics.current, Box::new(record));
        let signature = self.types.function(Signature::default());
        let call = self.helper(Helper::Call(signature));
        let exception = self.temporary(ty);
        let body = vec![
            hir::Statement::Expression(make(ty, show)),
            statement(ExpressionKind::Call(call, vec![function])),
        ];
        vec![
            hir::Statement::Try(Box::new(hir::Try {
                body,
                exception,
                handler: vec![hir::Statement::Return(Some(local(exception, ty)))],
            })),
            hir::Statement::Return(Some(null(ty))),
        ]
    }

    /// Creates the function that runs a program with `defer`, given the functions to call.
    /// The same for what a goroutine runs.
    pub(crate) fn start_function(
        &mut self,
        name: &str,
        entry: &[FunctionIndex],
    ) -> Result<Vec<FunctionIndex>> {
        let Some(panics) = self.panics else {
            return Ok(entry.to_vec());
        };
        let index = self.new_function(Signature::default());
        self.frame = crate::check::Frame::default();
        let ty = Type::Ref(panics.record);
        let exception = self.temporary(ty);
        let calls = entry
            .iter()
            .map(|&function| statement(ExpressionKind::Call(function, Vec::new())));
        let body = calls.collect();
        let arguments = vec![local(exception, ty)];
        let report = self.call_library(Position::LIBRARY, "reportPanic", arguments)?;
        self.code[index] = Some(hir::Function {
            name: name.to_owned(),
            parameter_count: 0,
            locals: std::mem::take(&mut self.frame.locals),
            result: None,
            is_traced: false,
            is_uninterrupted: false,
            body: vec![hir::Statement::Try(Box::new(hir::Try {
                body,
                exception,
                handler: vec![report],
            }))],
        });
        Ok(vec![FunctionIndex(index)])
    }
}

fn library_call(
    position: Position,
    function: usize,
    arguments: Vec<hir::Expression>,
) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: ExpressionKind::Call(FunctionIndex(function), arguments),
        location: Some(location(position)),
    })
}
