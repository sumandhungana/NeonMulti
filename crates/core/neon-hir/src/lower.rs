//! Lowers HIR to NIR.
//!
//! Variables become SSA values. Where control flow meets, the joining block gets
//! a parameter for each variable that the construct assigns; all others have the
//! same value on every path.

use std::collections::{BTreeSet, HashMap};
use std::error::Error;
use std::fmt;

use neon_abi::runtime::{self, RuntimeFunction};
use neon_nir::{
    BlockId, Constant, DataId, Field, FunctionId, GlobalId, HeapType, HeapTypeId, HeapTypeKind,
    Instruction, InstructionKind, IntPredicate, JumpTarget, Module, Signature, SourceLocation,
    Terminator, TerminatorKind, Type, ValueId,
};

use crate::{
    Expression, ExpressionKind, Function, LocalId, Loop, LoopId, Program, Statement, Switch,
};

/// A defect in an HIR program, caused by a bug in the frontend that built it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LowerError {
    /// Control can reach the end of a function that must return a value.
    MissingReturn(String),
    /// A `break` or `continue` names a loop that does not surround it.
    UnknownLoop(String),
    /// A variable is used outside of its lifetime.
    UnknownLocal(String),
    /// A value is needed from an expression that has none.
    MissingValue(String),
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (function, problem) = match self {
            Self::MissingReturn(function) => (function, "does not return a value on every path"),
            Self::UnknownLoop(function) => (function, "leaves a loop it is not in"),
            Self::UnknownLocal(function) => (function, "uses a variable outside of its lifetime"),
            Self::MissingValue(function) => {
                (function, "uses the value of an expression without one")
            }
        };
        write!(f, "invalid HIR: function `{function}` {problem}")
    }
}

impl Error for LowerError {}

/// Lowers a program to NIR.
///
/// If the program has entry functions, the result has a function `main` that calls
/// them and returns the exit code 0.
///
/// # Errors
///
/// Fails if the program breaks a rule of HIR. Type errors are left to the NIR
/// verifier.
pub fn lower(program: &Program) -> Result<Module, LowerError> {
    let mut module = Module::new(&*program.name);
    for path in &program.source_files {
        module.metadata.add_source_file(&**path);
    }
    let mut shared = Shared {
        program,
        module,
        heap_types: vec![None; program.heap_types.len()],
        globals: Vec::new(),
        functions: Vec::new(),
        runtime: HashMap::new(),
        data: HashMap::new(),
    };
    for global in &program.globals {
        let initial = shared.constant(global.initial);
        let global = shared.module.add_global(&*global.name, initial);
        shared.globals.push(global);
    }
    for function in &program.functions {
        let parameters: Vec<Type> = function.locals[..function.parameter_count]
            .iter()
            .map(|local| shared.ty(local.ty))
            .collect();
        let signature = Signature::new(parameters, function.result.map(|ty| shared.ty(ty)));
        let function = neon_nir::Function::new(&*function.name, signature);
        let function = shared.module.add_function(function);
        shared.functions.push(function);
    }

    for (index, function) in program.functions.iter().enumerate() {
        let id = shared.functions[index];
        let lowered = FunctionLowering::new(&mut shared, function, id).lower()?;
        if let Some(slot) = shared.module.function_mut(id) {
            *slot = lowered;
        }
    }

    if !program.entry.is_empty() {
        let flush = shared.runtime(&runtime::FLUSH, Signature::new([], None));
        let mut main = neon_nir::Function::new("main", Signature::new([], Some(Type::I32)));
        let block = main.add_block("entry");
        for entry in &program.entry {
            let callee = shared.functions[entry.0];
            let arguments = Vec::new();
            main.push_effect(block, InstructionKind::Call { callee, arguments });
        }
        let (callee, arguments) = (flush, Vec::new());
        main.push_effect(block, InstructionKind::RuntimeCall { callee, arguments });
        let status = InstructionKind::Const(Constant::I32(0));
        let status = main.push_value(block, status, Type::I32);
        main.set_terminator(block, TerminatorKind::Return(Some(status)));
        shared.module.add_function(main);
    }
    Ok(shared.module)
}

/// What the functions of a program have in common.
struct Shared<'a> {
    program: &'a Program,
    module: Module,
    /// Indexed by HIR heap type. `None` until it is used.
    heap_types: Vec<Option<HeapTypeId>>,
    /// Indexed by HIR global.
    globals: Vec<GlobalId>,
    /// Indexed by HIR function.
    functions: Vec<FunctionId>,
    runtime: HashMap<&'static str, FunctionId>,
    data: HashMap<Vec<u8>, DataId>,
}

impl Shared<'_> {
    /// Returns a runtime function, declaring it on first use.
    fn runtime(&mut self, function: &RuntimeFunction, signature: Signature) -> FunctionId {
        let module = &mut self.module;
        *self.runtime.entry(function.symbol).or_insert_with(|| {
            module.add_function(neon_nir::Function::runtime(function.symbol, signature))
        })
    }

    /// Translates a type, whose heap type the module may not have yet.
    fn ty(&mut self, ty: Type) -> Type {
        match ty {
            Type::Ref(heap_type) => Type::Ref(self.heap_type(heap_type)),
            other => other,
        }
    }

    fn heap_type(&mut self, id: HeapTypeId) -> HeapTypeId {
        let index = id.as_u32() as usize;
        if let Some(id) = self.heap_types[index] {
            return id;
        }
        // Registered before its parts, which may refer back to it.
        let source = &self.program.heap_types[index];
        let id = self.module.add_heap_type(HeapType::opaque(&*source.name));
        self.heap_types[index] = Some(id);
        let kind = match &source.kind {
            HeapTypeKind::Opaque => HeapTypeKind::Opaque,
            HeapTypeKind::Array(element) => HeapTypeKind::Array(self.ty(*element)),
            HeapTypeKind::Object(fields) => HeapTypeKind::Object(
                fields
                    .iter()
                    .map(|field| Field {
                        name: field.name.clone(),
                        ty: self.ty(field.ty),
                    })
                    .collect(),
            ),
        };
        let supertypes = source.supertypes.iter();
        let supertypes = supertypes
            .map(|&supertype| self.heap_type(supertype))
            .collect();
        if let Some(heap_type) = self.module.heap_type_mut(id) {
            heap_type.kind = kind;
            heap_type.supertypes = supertypes;
        }
        id
    }

    fn constant(&mut self, constant: Constant) -> Constant {
        match constant {
            Constant::NullRef(heap_type) => Constant::NullRef(self.heap_type(heap_type)),
            other => other,
        }
    }

    /// Returns constant data with the given contents, sharing equal ones.
    fn data(&mut self, bytes: &[u8]) -> DataId {
        if let Some(&id) = self.data.get(bytes) {
            return id;
        }
        let name = format!("text{}", self.data.len());
        let id = self.module.add_data(name, bytes);
        self.data.insert(bytes.to_vec(), id);
        id
    }
}

const fn zero(ty: Type) -> Constant {
    match ty {
        Type::Bool => Constant::Bool(false),
        Type::I8 => Constant::I8(0),
        Type::I16 => Constant::I16(0),
        Type::I32 => Constant::I32(0),
        Type::I64 => Constant::I64(0),
        Type::F32 => Constant::F32(0.0),
        Type::F64 => Constant::F64(0.0),
        Type::Ptr => Constant::NullPtr,
        Type::Ref(heap_type) => Constant::NullRef(heap_type),
    }
}

/// The value of each variable that is alive.
type Values = Vec<Option<ValueId>>;

/// A block that several paths may lead to. It is created when the first does.
struct Join {
    name: &'static str,
    /// The type of an additional value that every path provides.
    result: Option<Type>,
    /// The variables that may differ between paths.
    changed: Vec<LocalId>,
    /// The values of all other variables.
    base: Values,
    block: Option<BlockId>,
}

struct LoopTargets {
    id: LoopId,
    break_to: Join,
    /// `None` for a switch, which `continue` passes over.
    continue_to: Option<Join>,
}

struct FunctionLowering<'a, 's> {
    shared: &'s mut Shared<'a>,
    source: &'a Function,
    function: neon_nir::Function,
    /// The block being filled, or `None` where control cannot reach.
    block: Option<BlockId>,
    values: Values,
    loops: Vec<LoopTargets>,
    location: Option<SourceLocation>,
}

impl<'a, 's> FunctionLowering<'a, 's> {
    fn new(shared: &'s mut Shared<'a>, source: &'a Function, id: FunctionId) -> Self {
        let function = shared.module.functions()[id.as_u32() as usize].clone();
        Self {
            shared,
            source,
            function,
            block: None,
            values: vec![None; source.locals.len()],
            loops: Vec::new(),
            location: None,
        }
    }

    fn lower(mut self) -> Result<neon_nir::Function, LowerError> {
        for (index, parameter) in self.function.parameters().to_vec().into_iter().enumerate() {
            let name = &*self.source.locals[index].name;
            self.function.set_value_name(parameter, name);
            self.values[index] = Some(parameter);
        }
        self.block = Some(self.function.add_block("entry"));
        self.statements(&self.source.body)?;
        if self.block.is_some() {
            if self.source.result.is_some() {
                return Err(LowerError::MissingReturn(self.source.name.clone()));
            }
            self.terminate(TerminatorKind::Return(None));
        }
        Ok(self.function)
    }

    // Emission. Nothing is emitted where control cannot reach.

    fn push(&mut self, kind: InstructionKind, ty: Type) -> ValueId {
        let ty = self.shared.ty(ty);
        let result = self.function.add_value(ty);
        self.push_instruction(kind, Some(result));
        result
    }

    fn push_instruction(&mut self, kind: InstructionKind, result: Option<ValueId>) {
        if let Some(block) = self.block {
            self.function.push_instruction(
                block,
                Instruction {
                    result,
                    kind,
                    location: self.location,
                },
            );
        }
    }

    fn constant(&mut self, constant: Constant) -> ValueId {
        let ty = constant.ty();
        let constant = self.shared.constant(constant);
        self.push(InstructionKind::Const(constant), ty)
    }

    fn data(&mut self, bytes: &[u8]) -> ValueId {
        let data = self.shared.data(bytes);
        self.push(InstructionKind::DataAddress(data), Type::Ptr)
    }

    /// Ends the current block.
    fn terminate(&mut self, kind: TerminatorKind) {
        if let Some(block) = self.block.take() {
            let location = self.location;
            self.function
                .set_terminator(block, Terminator { kind, location });
        }
    }

    // Joins

    fn join(&self, name: &'static str, result: Option<Type>, changed: &[LocalId]) -> Join {
        Join {
            name,
            result,
            changed: changed.to_vec(),
            base: self.values.clone(),
            block: None,
        }
    }

    /// Builds a jump into a join, passing the current values of its variables.
    fn target(
        &mut self,
        join: &mut Join,
        result: Option<ValueId>,
    ) -> Result<JumpTarget, LowerError> {
        let block = match join.block {
            Some(block) => block,
            None => {
                let block = self.function.add_block(join.name);
                if let Some(ty) = join.result {
                    let ty = self.shared.ty(ty);
                    self.function.add_block_parameter(block, ty);
                }
                for local in &join.changed {
                    let local = &self.source.locals[local.0];
                    let ty = self.shared.ty(local.ty);
                    let parameter = self.function.add_block_parameter(block, ty);
                    self.function.set_value_name(parameter, &*local.name);
                }
                *join.block.insert(block)
            }
        };
        let mut arguments: Vec<ValueId> = result.into_iter().collect();
        for &local in &join.changed {
            arguments.push(self.local(local)?);
        }
        Ok(JumpTarget { block, arguments })
    }

    fn jump(&mut self, join: &mut Join, result: Option<ValueId>) -> Result<(), LowerError> {
        if self.block.is_some() {
            let target = self.target(join, result)?;
            self.terminate(TerminatorKind::Jump(target));
        }
        Ok(())
    }

    /// Continues in a join, or nowhere if no path leads to it. Returns the
    /// additional value.
    fn enter(&mut self, join: &Join) -> Option<ValueId> {
        self.block = join.block;
        self.values.clone_from(&join.base);
        let parameters = &self.function.block(join.block?)?.parameters;
        let (result, parameters) = match join.result {
            Some(_) => (parameters.first().copied(), &parameters[1..]),
            None => (None, &parameters[..]),
        };
        for (local, &parameter) in join.changed.iter().zip(parameters) {
            self.values[local.0] = Some(parameter);
        }
        result
    }

    /// Ends the current block by choosing between two new ones.
    fn branch(&mut self, condition: ValueId, names: [&str; 2]) -> [BlockId; 2] {
        let blocks = names.map(|name| self.function.add_block(name));
        let [then_target, else_target] = blocks.map(|block| JumpTarget::new(block, []));
        self.terminate(TerminatorKind::Branch {
            condition,
            then_target,
            else_target,
        });
        blocks
    }

    fn local(&self, local: LocalId) -> Result<ValueId, LowerError> {
        self.values[local.0].ok_or_else(|| LowerError::UnknownLocal(self.source.name.clone()))
    }

    /// Limits a set of assigned variables to those alive now.
    fn alive(&self, assigned: BTreeSet<LocalId>) -> Vec<LocalId> {
        assigned
            .into_iter()
            .filter(|local| self.values[local.0].is_some())
            .collect()
    }

    // Statements

    fn statements(&mut self, statements: &'a [Statement]) -> Result<(), LowerError> {
        for statement in statements {
            // What follows a jump is never executed.
            if self.block.is_none() {
                break;
            }
            self.statement(statement)?;
        }
        Ok(())
    }

    fn statement(&mut self, statement: &'a Statement) -> Result<(), LowerError> {
        match statement {
            Statement::Declare(local, value) => {
                let value = match value {
                    Some(value) => self.value(value)?,
                    None => self.constant(zero(self.source.locals[local.0].ty)),
                };
                self.values[local.0] = Some(value);
            }
            Statement::Expression(expression) => {
                self.expression(expression)?;
            }
            Statement::Block(statements) => self.statements(statements)?,
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                let condition = self.value(condition)?;
                let mut assigned = BTreeSet::new();
                assigned_in(then_body, &mut assigned);
                assigned_in(else_body, &mut assigned);
                let changed = self.alive(assigned);
                let mut join = self.join("end", None, &changed);
                let [then_block, else_block] = self.branch(condition, ["then", "else"]);
                for (block, body) in [(then_block, then_body), (else_block, else_body)] {
                    self.block = Some(block);
                    self.values.clone_from(&join.base);
                    self.statements(body)?;
                    self.jump(&mut join, None)?;
                }
                self.enter(&join);
            }
            Statement::Loop(statement) => self.loop_statement(statement)?,
            Statement::Switch(statement) => self.switch_statement(statement)?,
            Statement::Break(id) | Statement::Continue(id) => {
                let unknown = || LowerError::UnknownLoop(self.source.name.clone());
                let position = self
                    .loops
                    .iter()
                    .rposition(|targets| targets.id == *id)
                    .ok_or_else(unknown)?;
                // Taken out so that `self` can be borrowed, then put back.
                let mut targets = self.loops.remove(position);
                let join = match statement {
                    Statement::Break(_) => Some(&mut targets.break_to),
                    _ => targets.continue_to.as_mut(),
                };
                let result = join
                    .ok_or_else(unknown)
                    .and_then(|join| self.jump(join, None));
                self.loops.insert(position, targets);
                result?;
            }
            Statement::Unreachable => self.terminate(TerminatorKind::Unreachable),
            Statement::Return(value) => {
                let value = match value {
                    Some(value) => Some(self.value(value)?),
                    None => None,
                };
                self.terminate(TerminatorKind::Return(value));
            }
        }
        Ok(())
    }

    fn loop_statement(&mut self, statement: &'a Loop) -> Result<(), LowerError> {
        let mut assigned = BTreeSet::new();
        assigned_in_loop(statement, &mut assigned);
        let changed = self.alive(assigned);

        let mut header = self.join("loop", None, &changed);
        self.jump(&mut header, None)?;
        self.enter(&header);
        let mut break_to = self.join("break", None, &changed);
        let continue_to = self.join("continue", None, &changed);

        if let Some(condition) = &statement.condition
            && !statement.is_condition_last
        {
            let condition = self.value(condition)?;
            let body = self.function.add_block("body");
            self.branch_or_leave(condition, JumpTarget::new(body, []), &mut break_to)?;
            self.block = Some(body);
        }

        self.loops.push(LoopTargets {
            id: statement.id,
            break_to,
            continue_to: Some(continue_to),
        });
        let result = self.statements(&statement.body);
        let Some(mut targets) = self.loops.pop() else {
            return result;
        };
        result?;
        if let Some(continue_to) = &mut targets.continue_to {
            self.jump(continue_to, None)?;
            self.enter(continue_to);
        }

        if self.block.is_some() {
            self.statements(&statement.update)?;
            self.push_instruction(InstructionKind::Safepoint, None);
            match &statement.condition {
                Some(condition) if statement.is_condition_last => {
                    let condition = self.value(condition)?;
                    let again = self.target(&mut header, None)?;
                    self.branch_or_leave(condition, again, &mut targets.break_to)?;
                }
                _ => self.jump(&mut header, None)?,
            }
        }
        self.enter(&targets.break_to);
        Ok(())
    }

    fn switch_statement(&mut self, statement: &'a Switch) -> Result<(), LowerError> {
        let value = self.value(&statement.value)?;
        let mut assigned = BTreeSet::new();
        for case in &statement.cases {
            assigned_in(&case.body, &mut assigned);
        }
        let changed = self.alive(assigned);
        let mut break_to = self.join("break", None, &changed);
        let mut joins: Vec<Join> = statement
            .cases
            .iter()
            .map(|_| self.join("case", None, &changed))
            .collect();

        // LLVM turns such chains of comparisons into jump tables.
        for (case, join) in statement.cases.iter().zip(&mut joins) {
            for &label in &case.labels {
                let label = self.constant(label);
                let is_equal = InstructionKind::ICmp {
                    predicate: IntPredicate::Eq,
                    lhs: value,
                    rhs: label,
                };
                let condition = self.push(is_equal, Type::Bool);
                let then_target = self.target(join, None)?;
                let next = self.function.add_block("next");
                self.terminate(TerminatorKind::Branch {
                    condition,
                    then_target,
                    else_target: JumpTarget::new(next, []),
                });
                self.block = Some(next);
            }
        }
        let default = statement.cases.iter().position(|case| case.is_default);
        self.jump(
            default.map_or(&mut break_to, |index| &mut joins[index]),
            None,
        )?;

        self.loops.push(LoopTargets {
            id: statement.id,
            break_to,
            continue_to: None,
        });
        for (case, join) in statement.cases.iter().zip(&mut joins) {
            // Control may also come from the end of the previous case.
            self.jump(join, None)?;
            self.enter(join);
            self.statements(&case.body)?;
        }
        if let Some(mut targets) = self.loops.pop() {
            self.jump(&mut targets.break_to, None)?;
            self.enter(&targets.break_to);
        }
        Ok(())
    }

    /// Continues at `target` if the condition is true, and leaves the loop
    /// otherwise.
    fn branch_or_leave(
        &mut self,
        condition: ValueId,
        target: JumpTarget,
        leave: &mut Join,
    ) -> Result<(), LowerError> {
        let else_target = self.target(leave, None)?;
        self.terminate(TerminatorKind::Branch {
            condition,
            then_target: target,
            else_target,
        });
        Ok(())
    }

    // Expressions

    fn arguments(&mut self, arguments: &'a [Expression]) -> Result<Vec<ValueId>, LowerError> {
        arguments
            .iter()
            .map(|argument| self.value(argument))
            .collect()
    }

    /// Evaluates an expression that must have a value.
    fn value(&mut self, expression: &'a Expression) -> Result<ValueId, LowerError> {
        self.expression(expression)?
            .ok_or_else(|| LowerError::MissingValue(self.source.name.clone()))
    }

    fn expression(&mut self, expression: &'a Expression) -> Result<Option<ValueId>, LowerError> {
        let outer = self.location;
        self.location = expression.location.or(outer);
        let result = self.expression_kind(expression);
        self.location = outer;
        result
    }

    fn expression_kind(
        &mut self,
        expression: &'a Expression,
    ) -> Result<Option<ValueId>, LowerError> {
        let kind = match &expression.kind {
            ExpressionKind::Constant(constant) => return Ok(Some(self.constant(*constant))),
            ExpressionKind::Data(bytes) => return Ok(Some(self.data(bytes))),
            ExpressionKind::Local(local) => return self.local(*local).map(Some),
            ExpressionKind::Assign(local, value) => {
                let value = self.value(value)?;
                self.values[local.0] = Some(value);
                return Ok(Some(value));
            }
            ExpressionKind::Exchange(local, value) => {
                let previous = self.local(*local)?;
                let value = self.value(value)?;
                self.values[local.0] = Some(value);
                return Ok(Some(previous));
            }
            ExpressionKind::Global(global) => {
                InstructionKind::GetGlobal(self.shared.globals[global.0])
            }
            ExpressionKind::AssignGlobal(global, value) => {
                let global = self.shared.globals[global.0];
                let value = self.value(value)?;
                self.push_instruction(InstructionKind::SetGlobal { global, value }, None);
                return Ok(Some(value));
            }
            ExpressionKind::ExchangeGlobal(global, value) => {
                let global = self.shared.globals[global.0];
                let ty = expression.ty.unwrap_or(Type::I32);
                let previous = self.push(InstructionKind::GetGlobal(global), ty);
                let value = self.value(value)?;
                self.push_instruction(InstructionKind::SetGlobal { global, value }, None);
                return Ok(Some(previous));
            }
            ExpressionKind::Sequence(statements, value) => {
                self.statements(statements)?;
                return self.expression(value);
            }
            ExpressionKind::TypeOf(value) => InstructionKind::TypeOf(self.value(value)?),
            ExpressionKind::TypeIndex(heap_type) => {
                InstructionKind::TypeIndex(self.shared.heap_type(*heap_type))
            }
            ExpressionKind::InstanceOf(heap_type, value) => InstructionKind::InstanceOf {
                heap_type: self.shared.heap_type(*heap_type),
                value: self.value(value)?,
            },
            ExpressionKind::Cast(value) => {
                let value = self.value(value)?;
                let Some(Type::Ref(heap_type)) = expression.ty else {
                    return Ok(Some(value));
                };
                let heap_type = self.shared.heap_type(heap_type);
                InstructionKind::Cast { heap_type, value }
            }
            ExpressionKind::NewObject(heap_type) => {
                InstructionKind::NewObject(self.shared.heap_type(*heap_type))
            }
            ExpressionKind::GetField(object, field) => InstructionKind::GetField {
                object: self.value(object)?,
                field: *field,
            },
            ExpressionKind::SetField(object, field, value) => {
                let object = self.value(object)?;
                let value = self.value(value)?;
                let kind = InstructionKind::SetField {
                    object,
                    field: *field,
                    value,
                };
                self.push_instruction(kind, None);
                return Ok(Some(value));
            }
            ExpressionKind::NewArray(heap_type, length) => {
                let heap_type = self.shared.heap_type(*heap_type);
                let length = self.value(length)?;
                InstructionKind::NewArray { heap_type, length }
            }
            ExpressionKind::DataArray(heap_type, bytes) => {
                let heap_type = self.shared.heap_type(*heap_type);
                let data = self.shared.data(bytes);
                InstructionKind::DataArray { heap_type, data }
            }
            ExpressionKind::ArrayLength(array) => InstructionKind::ArrayLength(self.value(array)?),
            ExpressionKind::ArrayGet(array, index) => {
                let array = self.value(array)?;
                let index = self.value(index)?;
                InstructionKind::ArrayGet { array, index }
            }
            ExpressionKind::ArraySet(array, index, value) => {
                let array = self.value(array)?;
                let index = self.value(index)?;
                let value = self.value(value)?;
                let kind = InstructionKind::ArraySet {
                    array,
                    index,
                    value,
                };
                self.push_instruction(kind, None);
                return Ok(Some(value));
            }
            ExpressionKind::RuntimeCall(function, arguments) => {
                let parameters: Vec<Type> = arguments
                    .iter()
                    .filter_map(|argument| argument.ty)
                    .map(|ty| self.shared.ty(ty))
                    .collect();
                let result = expression.ty.map(|ty| self.shared.ty(ty));
                let arguments = self.arguments(arguments)?;
                let callee = self
                    .shared
                    .runtime(function, Signature::new(parameters, result));
                InstructionKind::RuntimeCall { callee, arguments }
            }
            ExpressionKind::And(lhs, rhs) => return self.short_circuit(lhs, rhs, false).map(Some),
            ExpressionKind::Or(lhs, rhs) => return self.short_circuit(lhs, rhs, true).map(Some),
            ExpressionKind::Conditional(condition, then_value, else_value) => {
                let condition = self.value(condition)?;
                let mut assigned = BTreeSet::new();
                assigned_in_expression(then_value, &mut assigned);
                assigned_in_expression(else_value, &mut assigned);
                let changed = self.alive(assigned);
                let mut join = self.join("end", expression.ty, &changed);
                let [then_block, else_block] = self.branch(condition, ["then", "else"]);
                for (block, value) in [(then_block, then_value), (else_block, else_value)] {
                    self.block = Some(block);
                    self.values.clone_from(&join.base);
                    let value = self.value(value)?;
                    self.jump(&mut join, Some(value))?;
                }
                return Ok(self.enter(&join));
            }
            ExpressionKind::Call(function, arguments) => {
                let callee = self.shared.functions[function.0];
                let arguments = self.arguments(arguments)?;
                InstructionKind::Call { callee, arguments }
            }
            ExpressionKind::Binary(op, lhs, rhs) => {
                let lhs = self.value(lhs)?;
                let rhs = self.value(rhs)?;
                InstructionKind::Binary { op: *op, lhs, rhs }
            }
            ExpressionKind::CheckedDivide {
                op,
                lhs,
                rhs: divisor,
                message,
            } => {
                let lhs = self.value(lhs)?;
                let rhs = self.value(divisor)?;
                self.check_divisor(divisor, rhs, message);
                InstructionKind::Binary { op: *op, lhs, rhs }
            }
            ExpressionKind::FloatNegate(operand) => InstructionKind::FNeg(self.value(operand)?),
            ExpressionKind::CompareInt(predicate, lhs, rhs) => InstructionKind::ICmp {
                predicate: *predicate,
                lhs: self.value(lhs)?,
                rhs: self.value(rhs)?,
            },
            ExpressionKind::CompareFloat(predicate, lhs, rhs) => InstructionKind::FCmp {
                predicate: *predicate,
                lhs: self.value(lhs)?,
                rhs: self.value(rhs)?,
            },
            ExpressionKind::Convert(op, operand) => {
                let operand = self.value(operand)?;
                let Some(ty) = expression.ty else {
                    return Ok(None);
                };
                let op = *op;
                InstructionKind::Convert { op, ty, operand }
            }
        };
        Ok(match expression.ty {
            Some(ty) => Some(self.push(kind, ty)),
            None => {
                self.push_instruction(kind, None);
                None
            }
        })
    }

    /// Evaluates `rhs` unless `lhs` equals `decisive`, which is then the result.
    fn short_circuit(
        &mut self,
        lhs: &'a Expression,
        rhs: &'a Expression,
        decisive: bool,
    ) -> Result<ValueId, LowerError> {
        let lhs = self.value(lhs)?;
        let mut assigned = BTreeSet::new();
        assigned_in_expression(rhs, &mut assigned);
        let changed = self.alive(assigned);
        let mut join = self.join("end", Some(Type::Bool), &changed);
        let evaluate = JumpTarget::new(self.function.add_block("then"), []);
        // Here `lhs` is known to equal `decisive`.
        let skip = self.target(&mut join, Some(lhs))?;
        let block = evaluate.block;
        let (then_target, else_target) = if decisive {
            (skip, evaluate)
        } else {
            (evaluate, skip)
        };
        self.terminate(TerminatorKind::Branch {
            condition: lhs,
            then_target,
            else_target,
        });
        self.block = Some(block);
        let rhs = self.value(rhs)?;
        self.jump(&mut join, Some(rhs))?;
        self.enter(&join)
            .ok_or_else(|| LowerError::MissingValue(self.source.name.clone()))
    }

    /// Ends the program with a message if `value` is zero.
    fn check_divisor(&mut self, divisor: &Expression, value: ValueId, message: &str) {
        let zero = match divisor.kind {
            ExpressionKind::Constant(constant) if constant != zero(constant.ty()) => return,
            _ => self.constant(zero(divisor.ty.unwrap_or(Type::I32))),
        };
        let is_zero = InstructionKind::ICmp {
            predicate: IntPredicate::Eq,
            lhs: value,
            rhs: zero,
        };
        let is_zero = self.push(is_zero, Type::Bool);
        let [fail, next] = self.branch(is_zero, ["fail", "next"]);
        self.block = Some(fail);
        let text = self.data(message.as_bytes());
        let length = self.constant(Constant::I64(
            i64::try_from(message.len()).unwrap_or(i64::MAX),
        ));
        let signature = Signature::new([Type::Ptr, Type::I64], None);
        let callee = self.shared.runtime(&runtime::FAIL, signature);
        let arguments = vec![text, length];
        self.push_instruction(InstructionKind::RuntimeCall { callee, arguments }, None);
        self.terminate(TerminatorKind::Unreachable);
        self.block = Some(next);
    }
}

/// Collects the variables that statements assign.
fn assigned_in(statements: &[Statement], assigned: &mut BTreeSet<LocalId>) {
    for statement in statements {
        match statement {
            Statement::Declare(local, value) => {
                assigned.insert(*local);
                if let Some(value) = value {
                    assigned_in_expression(value, assigned);
                }
            }
            Statement::Expression(expression) | Statement::Return(Some(expression)) => {
                assigned_in_expression(expression, assigned);
            }
            Statement::Block(statements) => assigned_in(statements, assigned),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                assigned_in_expression(condition, assigned);
                assigned_in(then_body, assigned);
                assigned_in(else_body, assigned);
            }
            Statement::Loop(statement) => assigned_in_loop(statement, assigned),
            Statement::Switch(statement) => {
                assigned_in_expression(&statement.value, assigned);
                for case in &statement.cases {
                    assigned_in(&case.body, assigned);
                }
            }
            Statement::Break(_)
            | Statement::Continue(_)
            | Statement::Unreachable
            | Statement::Return(None) => {}
        }
    }
}

fn assigned_in_loop(statement: &Loop, assigned: &mut BTreeSet<LocalId>) {
    if let Some(condition) = &statement.condition {
        assigned_in_expression(condition, assigned);
    }
    assigned_in(&statement.body, assigned);
    assigned_in(&statement.update, assigned);
}

fn assigned_in_expression(expression: &Expression, assigned: &mut BTreeSet<LocalId>) {
    match &expression.kind {
        ExpressionKind::Constant(_)
        | ExpressionKind::NewObject(_)
        | ExpressionKind::TypeIndex(_)
        | ExpressionKind::DataArray(..)
        | ExpressionKind::Data(_)
        | ExpressionKind::Local(_)
        | ExpressionKind::Global(_) => {}
        ExpressionKind::AssignGlobal(_, value) | ExpressionKind::ExchangeGlobal(_, value) => {
            assigned_in_expression(value, assigned);
        }
        ExpressionKind::Sequence(statements, value) => {
            assigned_in(statements, assigned);
            assigned_in_expression(value, assigned);
        }
        ExpressionKind::Assign(local, value) | ExpressionKind::Exchange(local, value) => {
            assigned.insert(*local);
            assigned_in_expression(value, assigned);
        }
        ExpressionKind::Binary(_, lhs, rhs)
        | ExpressionKind::CheckedDivide { lhs, rhs, .. }
        | ExpressionKind::CompareInt(_, lhs, rhs)
        | ExpressionKind::CompareFloat(_, lhs, rhs)
        | ExpressionKind::ArrayGet(lhs, rhs)
        | ExpressionKind::SetField(lhs, _, rhs)
        | ExpressionKind::And(lhs, rhs)
        | ExpressionKind::Or(lhs, rhs) => {
            assigned_in_expression(lhs, assigned);
            assigned_in_expression(rhs, assigned);
        }
        ExpressionKind::FloatNegate(operand)
        | ExpressionKind::Convert(_, operand)
        | ExpressionKind::NewArray(_, operand)
        | ExpressionKind::GetField(operand, _)
        | ExpressionKind::TypeOf(operand)
        | ExpressionKind::InstanceOf(_, operand)
        | ExpressionKind::Cast(operand)
        | ExpressionKind::ArrayLength(operand) => {
            assigned_in_expression(operand, assigned);
        }
        ExpressionKind::Conditional(condition, then_value, else_value)
        | ExpressionKind::ArraySet(condition, then_value, else_value) => {
            for operand in [condition, then_value, else_value] {
                assigned_in_expression(operand, assigned);
            }
        }
        ExpressionKind::Call(_, arguments) | ExpressionKind::RuntimeCall(_, arguments) => {
            for argument in arguments {
                assigned_in_expression(argument, assigned);
            }
        }
    }
}
