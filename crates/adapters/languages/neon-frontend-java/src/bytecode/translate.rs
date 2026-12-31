//! Turns the instructions of a method into HIR.
//!
//! Each place on the operand stack becomes a variable, and so does each local variable of the
//! bytecode, once for each kind of value that it has. Every block finds its values there, however
//! it is reached. The types of all values are determined first, without trusting what the class
//! file says about them.

use std::collections::{BTreeSet, HashMap};

use neon_hir as hir;
use neon_hir::{LocalId, LoopId};
use neon_nir::{Constant as Value, ConvertOp, FieldIndex, SourceLocation, Type};

use crate::ast::{BinaryOp, UnaryOp};
use crate::calls::Given;
use crate::check::{MethodChecker, Result};
use crate::classes::{ClassIndex, Method, OBJECT_CLASS};
use crate::error::{JavaError, Position};
use crate::types::{JavaType, OBJECT};
use crate::values::{
    array_get, array_length, array_set, as_type, compare, constant, convert, expression, sequence,
    string, unary,
};

use super::class_file::{Code, Constant, Member, Problem};
use super::declare::{field_type, method_types, reference_type};
use super::flow::{Flow, Protected, is_jump};
use super::instructions::{Condition, Instruction, Kind, Operation, StackOperation, decode};

/// How deeply statements may be nested. Later stages recurse this deeply.
const MAXIMUM_DEPTH: usize = 200;

/// What is known about a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueType {
    /// Its type: that of a kind of number, or any type of reference.
    Ready(JavaType),
    /// An object whose constructor has not run, by the instruction that created it.
    New(usize),
    /// The object that a constructor belongs to, before it called another one.
    This,
}

impl ValueType {
    fn kind(self) -> Kind {
        match self {
            Self::Ready(ty) => kind_of(ty),
            Self::New(_) | Self::This => Kind::Reference,
        }
    }

    /// The type, for all uses that need a complete object.
    fn ready(self, position: Position) -> Result<JavaType> {
        match self {
            Self::Ready(ty) => Ok(ty),
            _ => contradiction(position, "an object is used before its constructor has run"),
        }
    }
}

fn kind_of(ty: JavaType) -> Kind {
    match ty {
        JavaType::Int => Kind::Int,
        JavaType::Long => Kind::Long,
        JavaType::Float => Kind::Float,
        JavaType::Double => Kind::Double,
        _ => Kind::Reference,
    }
}

impl Kind {
    /// The type of variables for values of this kind.
    const fn stored(self) -> JavaType {
        match self {
            Self::Int => JavaType::Int,
            Self::Long => JavaType::Long,
            Self::Float => JavaType::Float,
            Self::Double => JavaType::Double,
            Self::Reference => OBJECT,
        }
    }

    const fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

/// The type that a value has on the stack.
fn on_stack(ty: JavaType) -> JavaType {
    match ty {
        JavaType::Boolean | JavaType::Byte | JavaType::Short | JavaType::Char => JavaType::Int,
        ty => ty,
    }
}

/// The types of all values between two instructions.
#[derive(Debug, Clone, PartialEq)]
struct Types {
    locals: Vec<Option<ValueType>>,
    stack: Vec<ValueType>,
}

/// Where a value is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Local(usize),
    /// Counted from the bottom.
    Stack(usize),
}

/// A jump, or a block that follows where it is.
enum Next {
    Jump(hir::Statement),
    Inline(usize),
}

struct Translator<'t, 'c, 'a> {
    checker: &'t mut MethodChecker<'c, 'a>,
    code: &'a Code,
    /// The start of the method, for problems that concern all of it.
    start: Position,
    instructions: Vec<Instruction>,
    flow: Flow,
    /// The types at the start of each block that can be reached.
    types: Vec<Option<Types>>,
    variables: HashMap<(Place, Kind), LocalId>,
    /// What a labelled block and a loop are left or repeated by.
    labels: Vec<LoopId>,
    loops: Vec<LoopId>,
    /// For the initialization of a class, what leaves its code.
    exit: Option<LoopId>,
    /// The classes that each handler catches, or `None` for all.
    caught: Vec<Option<JavaType>>,
    /// The object whose lock the method holds.
    lock: Option<hir::Expression>,
    /// Whether an unsupported instruction ends the program instead of its compilation.
    is_tolerant: bool,
}

/// Stops the translation of code that would not pass the verifier of Java.
fn contradiction<T>(position: Position, what: &str) -> Result<T> {
    position.semantic(format!("the class file is damaged: {what}"))
}

type Rearranged = (usize, &'static [usize]);

/// How an operation on the stack changes it: the number of values it takes, and which of those
/// it puts back, counted from the lowest one.
fn rearrange(operation: StackOperation, stack: &[ValueType]) -> Option<Rearranged> {
    use StackOperation as Stack;

    // Whether the value at a depth takes two places.
    let wide = |depth: usize| {
        let index = stack.len().checked_sub(depth + 1)?;
        Some(stack[index].kind().is_wide())
    };
    let narrow = |count: usize| (0..count).all(|depth| wide(depth) == Some(false));
    let top = wide(0)?;
    Some(match operation {
        Stack::Pop if narrow(1) => (1, &[]),
        Stack::Pop2 if top => (1, &[]),
        Stack::Pop2 if narrow(2) => (2, &[]),
        Stack::Duplicate if narrow(1) => (1, &[0, 0]),
        Stack::DuplicateBelow1 if narrow(2) => (2, &[1, 0, 1]),
        Stack::DuplicateBelow2 if narrow(1) && wide(1)? => (2, &[1, 0, 1]),
        Stack::DuplicateBelow2 if narrow(3) => (3, &[2, 0, 1, 2]),
        Stack::Duplicate2 if top => (1, &[0, 0]),
        Stack::Duplicate2 if narrow(2) => (2, &[0, 1, 0, 1]),
        Stack::Duplicate2Below1 if top && !wide(1)? => (2, &[1, 0, 1]),
        Stack::Duplicate2Below1 if narrow(3) => (3, &[1, 2, 0, 1, 2]),
        Stack::Duplicate2Below2 if top && wide(1)? => (2, &[1, 0, 1]),
        Stack::Duplicate2Below2 if top && !wide(2)? => (3, &[2, 0, 1, 2]),
        Stack::Duplicate2Below2 if narrow(2) && wide(2)? => (3, &[1, 2, 0, 1, 2]),
        Stack::Duplicate2Below2 if narrow(4) => (4, &[2, 3, 0, 1, 2, 3]),
        Stack::Swap if narrow(2) => (2, &[1, 0]),
        _ => return None,
    })
}

impl<'a> MethodChecker<'_, 'a> {
    /// Translates the body of a method or constructor, whose parameters are declared after the
    /// object that it belongs to, or of the code that initializes a class.
    pub(crate) fn compiled(
        &mut self,
        code: &'a Code,
        start: Position,
    ) -> Result<Vec<hir::Statement>> {
        let at = |problem: Problem| problem.at(start);
        let mut instructions = decode(&code.bytes).map_err(at)?;
        let (protected, caught) = self.handlers(code, &instructions, start)?;
        let Some(flow) = Flow::new(&mut instructions, &protected) else {
            return start.unsupported("loops with several entries in bytecode");
        };
        let count = flow.blocks.len();
        let mut ids = || (0..count).map(|_| self.new_target_id()).collect::<Vec<_>>();
        let (labels, loops) = (ids(), ids());
        let exit = code.is_initializer.then(|| self.new_target_id());
        let is_tolerant = self.classes.is_tolerant(self.class);
        let before = self.state.clone();
        let parameter_count = if code.is_initializer {
            0
        } else {
            self.locals.len()
        };
        let mut locking = Vec::new();
        let lock = if code.is_synchronized {
            let (ty, lock) = match self.this {
                Some(this) => self.local(this),
                None => self.class_literal(None)?,
            };
            let lock = self.hold(OBJECT, convert(lock, ty, OBJECT), &mut locking);
            locking.push(self.lock(true, lock.clone()));
            Some(lock)
        } else {
            None
        };
        let mut translator = Translator {
            checker: self,
            code,
            start,
            instructions,
            flow,
            types: vec![None; count],
            variables: HashMap::new(),
            labels,
            loops,
            exit,
            caught,
            lock: lock.clone(),
            is_tolerant,
        };
        let mut body = translator.parameters(parameter_count)?;
        translator.determine_types()?;
        translator.blocks(0, &mut body, 0)?;
        let mut variables: Vec<_> = translator.variables.into_values().collect();
        variables.sort_unstable_by_key(|variable| variable.0);
        let declarations = variables.into_iter();
        let declarations = declarations.map(|variable| hir::Statement::Declare(variable, None));
        body.splice(0..0, declarations);
        if let Some(lock) = lock {
            let throwable = self.throwable();
            let exception = self.new_local("exception", throwable, true);
            let value = expression(throwable.nir(), hir::ExpressionKind::Local(exception));
            locking.push(hir::Statement::Try(Box::new(hir::Try {
                body,
                exception,
                handler: vec![self.lock(false, lock), hir::Statement::Throw(value)],
            })));
            body = locking;
        }
        // Only the initialization of a class continues after its code.
        self.state = None;
        if let Some(exit) = exit {
            body = vec![labelled(exit, body)];
            if self.has_returned || !self.has_failed {
                self.state = before;
            }
        }
        Ok(body)
    }

    fn throwable(&self) -> JavaType {
        self.classes.throwable().erased()
    }

    /// Takes a lock, or gives it back.
    fn lock(&self, is_entry: bool, object: hir::Expression) -> hir::Statement {
        let name = if is_entry { "$enter" } else { "$exit" };
        let call = self.library_call("Thread", name, &[OBJECT], vec![object]);
        hir::Statement::Expression(call)
    }

    /// Finds the instructions that handlers belong to, and the classes that they catch.
    fn handlers(
        &self,
        code: &Code,
        instructions: &[Instruction],
        start: Position,
    ) -> Result<(Vec<Protected>, Vec<Option<JavaType>>)> {
        let mut protected = Vec::new();
        let mut caught = Vec::new();
        let find = |offset: usize| {
            instructions
                .binary_search_by_key(&offset, |i| i.offset)
                .ok()
        };
        for handler in &code.handlers {
            let end = if handler.end == code.bytes.len() {
                Some(instructions.len())
            } else {
                find(handler.end)
            };
            let (Some(first), Some(end), Some(target)) =
                (find(handler.start), end, find(handler.target))
            else {
                return contradiction(start, "a handler belongs to no instruction");
            };
            if first >= end {
                return contradiction(start, "a handler belongs to no instruction");
            }
            let class = if handler.class == 0 {
                None
            } else {
                let name = code.constants.class(handler.class);
                let name = name.and_then(|name| reference_type(&name, start));
                let name = name.map_err(|problem| problem.at(start))?;
                // There can be no objects of a class that does not exist.
                let Ok(ty) = self.resolve(&name) else {
                    continue;
                };
                if !ty.widens_to(self.classes.throwable()) {
                    return contradiction(
                        start,
                        "a handler catches something else than exceptions",
                    );
                }
                Some(ty.erased())
            };
            protected.push(Protected {
                instructions: first..end,
                target,
            });
            caught.push(class);
        }
        Ok((protected, caught))
    }
}

/// How a call finds its method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Static,
    /// By the class of the object.
    Virtual,
    /// Exactly the method that is named.
    Special,
}

/// Creates statements that `Break(id)` can leave.
fn labelled(id: LoopId, body: Vec<hir::Statement>) -> hir::Statement {
    hir::Statement::Switch(hir::Switch {
        id,
        value: constant(Value::I32(0)),
        cases: vec![hir::Case {
            labels: Vec::new(),
            is_default: true,
            body,
        }],
    })
}

impl<'a> Translator<'_, '_, 'a> {
    // Values and variables

    fn variable(&mut self, place: Place, kind: Kind) -> LocalId {
        if let Some(&variable) = self.variables.get(&(place, kind)) {
            return variable;
        }
        let name = match place {
            Place::Local(index) => format!("local {index}"),
            Place::Stack(index) => format!("stack {index}"),
        };
        let variable = self.checker.new_local(&name, kind.stored(), false);
        self.variables.insert((place, kind), variable);
        variable
    }

    /// Reads a value as the type of its variable.
    fn read(&mut self, place: Place, kind: Kind) -> hir::Expression {
        let variable = self.variable(place, kind);
        expression(kind.stored().nir(), hir::ExpressionKind::Local(variable))
    }

    fn write(&mut self, place: Place, kind: Kind, value: hir::Expression) -> hir::Statement {
        let variable = self.variable(place, kind);
        let value = Box::new(as_type(value, kind.stored()));
        let kind = hir::ExpressionKind::Assign(variable, value);
        hir::Statement::Expression(hir::Expression {
            ty: Some(self.checker.hir_locals[variable.0].ty),
            kind,
            location: None,
        })
    }

    /// Converts a value of any type to the one that it has on the stack.
    fn widen(value: hir::Expression, ty: JavaType) -> hir::Expression {
        match ty {
            JavaType::Boolean => {
                let kind = hir::ExpressionKind::Convert(ConvertOp::ZExt, Box::new(value));
                expression(Type::I32, kind)
            }
            ty if ty.is_reference() => as_type(value, OBJECT),
            ty => convert(value, ty, on_stack(ty)),
        }
    }

    /// Converts a value from the stack to the type that a variable, parameter or result has.
    fn narrow(
        &mut self,
        value: hir::Expression,
        from: ValueType,
        to: JavaType,
        position: Position,
    ) -> Result<hir::Expression> {
        let from = from.ready(position)?;
        if on_stack(to) != to {
            if from != JavaType::Int {
                return contradiction(position, "a value has the wrong type");
            }
            if to == JavaType::Boolean {
                // Only the lowest bit counts.
                let op = neon_nir::BinaryOp::And;
                let one = Box::new(constant(Value::I32(1)));
                let bit = hir::ExpressionKind::Binary(op, Box::new(value), one);
                let bit = expression(Type::I32, bit);
                let zero = constant(Value::I32(0));
                return Ok(compare(neon_nir::IntPredicate::Ne, bit, zero));
            }
            return Ok(convert(value, from, to));
        }
        if !to.is_reference() || !from.is_reference() {
            return if from == to {
                Ok(value)
            } else {
                contradiction(position, "a value has the wrong type")
            };
        }
        if from == JavaType::Null {
            return Ok(constant(to.zero()));
        }
        if from.widens_to(to) {
            return Ok(as_type(value, to));
        }
        // Java's verifier accepts any object as one of an interface, and finds out later.
        if matches!(to, JavaType::Class(class) if class.is_interface) {
            return Ok(self
                .checker
                .checked_cast(as_type(value, OBJECT), OBJECT, to));
        }
        contradiction(position, "a value has the wrong type")
    }

    /// Stores the parameters where the code expects them, and notes their types.
    fn parameters(&mut self, count: usize) -> Result<Vec<hir::Statement>> {
        let mut body = Vec::new();
        let mut locals = Vec::new();
        for index in 0..count {
            let ty = self.checker.locals[index].ty.erased();
            let value = expression(ty.nir(), hir::ExpressionKind::Local(LocalId(index)));
            let kind = kind_of(on_stack(ty));
            let value = Self::widen(value, ty);
            body.push(self.write(Place::Local(locals.len()), kind, value));
            locals.push(Some(if index == 0 && self.code.is_constructor {
                ValueType::This
            } else {
                ValueType::Ready(on_stack(ty))
            }));
            locals.extend(kind.is_wide().then_some(None));
        }
        if locals.len() > self.code.maximum_locals {
            return contradiction(self.start, "there are more variables than allowed");
        }
        locals.resize(self.code.maximum_locals, None);
        self.types[0] = Some(Types {
            locals,
            stack: Vec::new(),
        });
        Ok(body)
    }

    // Types

    fn position(&self, instruction: usize) -> Position {
        let line = self.code.line(self.instructions[instruction].offset);
        Position {
            line: line.max(1),
            ..self.start
        }
    }

    /// The place that stack traces show. Without lines in the class file, that is line 0.
    fn location(&self, position: Position) -> Option<SourceLocation> {
        let line = if self.code.lines.is_empty() {
            0
        } else {
            position.line
        };
        self.checker.location(Position { line, ..position })
    }

    /// Finds the types at the start of each block, by following all jumps until nothing changes.
    fn determine_types(&mut self) -> Result<()> {
        // The order is one in which most blocks are known before those after them.
        let mut pending = BTreeSet::from([(self.flow.blocks[0].order, 0)]);
        while let Some((_, block)) = pending.pop_first() {
            let Some(mut types) = self.types[block].clone() else {
                continue;
            };
            let range = self.flow.blocks[block].instructions.clone();
            let last = range.end - 1;
            let handlers = self.flow.blocks[block].handlers.clone();
            let result = range.clone().try_for_each(|index| {
                // An exception keeps the variables, and is alone on the stack.
                for &handler in &handlers {
                    let class = self.caught[handler].unwrap_or(self.checker.throwable());
                    let caught = Types {
                        locals: types.locals.clone(),
                        stack: vec![ValueType::Ready(class)],
                    };
                    let target = self.flow.handler_block(handler);
                    self.reach(target, &caught, self.position(index), &mut pending)?;
                }
                self.apply(index, &mut types)
            });
            match result {
                // The same happens when the block is translated, which then reports it.
                Err(_) if self.is_tolerant => continue,
                result => result?,
            }
            let mut next: Vec<usize> = self.instructions[last]
                .operation
                .targets()
                .into_iter()
                .map(|target| *target)
                .collect();
            if self.instructions[last].operation.continues() {
                next.push(range.end);
            }
            for target in next {
                let target = self.flow.block_at(target);
                self.reach(target, &types, self.position(last), &mut pending)?;
            }
        }
        Ok(())
    }

    /// Notes the types with which a block is reached. It has to be looked at again if they are
    /// new.
    fn reach(
        &mut self,
        block: usize,
        types: &Types,
        position: Position,
        pending: &mut BTreeSet<(usize, usize)>,
    ) -> Result<()> {
        let merged = match &self.types[block] {
            None => types.clone(),
            Some(known) => self.merge(known, types, position)?,
        };
        if self.types[block].as_ref() != Some(&merged) {
            self.types[block] = Some(merged);
            pending.insert((self.flow.blocks[block].order, block));
        }
        Ok(())
    }

    fn merge(&self, left: &Types, right: &Types, position: Position) -> Result<Types> {
        if left.stack.len() != right.stack.len() {
            return contradiction(position, "the stack has different sizes in one place");
        }
        let locals = left.locals.iter().zip(&right.locals);
        let locals = locals.map(|(&left, &right)| self.common(left?, right?));
        let stack = left.stack.iter().zip(&right.stack);
        let stack = stack.map(|(&left, &right)| self.common(left, right));
        let Some(stack) = stack.collect() else {
            return contradiction(position, "a value has different types in one place");
        };
        Ok(Types {
            locals: locals.collect(),
            stack,
        })
    }

    /// The type for a value of one type or another.
    fn common(&self, left: ValueType, right: ValueType) -> Option<ValueType> {
        if left == right {
            return Some(left);
        }
        let (ValueType::Ready(left), ValueType::Ready(right)) = (left, right) else {
            return None;
        };
        if !left.is_reference() || !right.is_reference() {
            return None;
        }
        if left.widens_to(right) {
            return Some(ValueType::Ready(right));
        }
        if right.widens_to(left) {
            return Some(ValueType::Ready(left));
        }
        let mut ty = left;
        while let JavaType::Class(class) = ty {
            if right.widens_to(ty) {
                return Some(ValueType::Ready(ty));
            }
            let superclass = self.checker.classes.list[class.index as usize].superclass;
            ty = self.checker.classes.raw_type(superclass?);
        }
        Some(ValueType::Ready(OBJECT))
    }

    /// Changes the types as an instruction does.
    fn apply(&self, index: usize, types: &mut Types) -> Result<()> {
        let position = self.position(index);
        let at = |problem: Problem| problem.at(position);
        let stack = &mut types.stack;
        let pop = |stack: &mut Vec<ValueType>, kind: Kind| match stack.pop() {
            Some(ty) if ty.kind() == kind => Ok(ty),
            Some(_) => contradiction(position, "a value has the wrong type"),
            None => contradiction(position, "a value is missing"),
        };
        let pop_ready = |stack: &mut Vec<ValueType>, kind: Kind| pop(stack, kind)?.ready(position);
        let push = |stack: &mut Vec<ValueType>, ty: JavaType| {
            stack.push(ValueType::Ready(on_stack(ty)));
        };
        match &self.instructions[index].operation {
            Operation::Nothing | Operation::Jump(_) | Operation::Unsupported(_) => {}
            Operation::Null => push(stack, JavaType::Null),
            Operation::Int(_) => push(stack, JavaType::Int),
            Operation::Long(_) => push(stack, JavaType::Long),
            Operation::Float(_) => push(stack, JavaType::Float),
            Operation::Double(_) => push(stack, JavaType::Double),
            Operation::Constant(index) => {
                let ty = match self.code.constants.get(*index).map_err(at)? {
                    Constant::Integer(_) => JavaType::Int,
                    Constant::Long(_) => JavaType::Long,
                    Constant::Float(_) => JavaType::Float,
                    Constant::Double(_) => JavaType::Double,
                    Constant::String(_) => JavaType::String,
                    Constant::Class(_) => {
                        let class = self.checker.classes.in_library("Class");
                        let class = class.map(|class| self.checker.classes.raw_type(class));
                        class.unwrap_or(OBJECT)
                    }
                    Constant::Other => return position.unsupported("this constant in bytecode"),
                    _ => return contradiction(position, "a constant is of the wrong kind"),
                };
                push(stack, ty);
            }
            Operation::Load(kind, local) => match types.locals.get(*local).copied().flatten() {
                Some(ty) if ty.kind() == *kind => stack.push(ty),
                _ => return contradiction(position, "a variable has no value of this type"),
            },
            Operation::Store(kind, local) => {
                let ty = pop(stack, *kind)?;
                let end = local + usize::from(kind.is_wide());
                if end >= types.locals.len() {
                    return contradiction(position, "there are more variables than allowed");
                }
                // This can replace half of another value.
                if let Some(before) = local.checked_sub(1)
                    && types.locals[before].is_some_and(|ty| ty.kind().is_wide())
                {
                    types.locals[before] = None;
                }
                types.locals[end] = None;
                types.locals[*local] = Some(ty);
            }
            Operation::Stack(operation) => {
                let Some((count, order)) = rearrange(*operation, stack) else {
                    return contradiction(position, "the stack does not have the right values");
                };
                let taken = stack.split_off(stack.len() - count);
                stack.extend(order.iter().map(|&index| taken[index]));
            }
            Operation::Binary(op, kind) => {
                let is_shift = matches!(
                    op,
                    BinaryOp::ShiftLeft | BinaryOp::ShiftRight | BinaryOp::ShiftRightUnsigned
                );
                pop(stack, if is_shift { Kind::Int } else { *kind })?;
                pop(stack, *kind)?;
                push(stack, kind.stored());
            }
            Operation::Negate(kind) => {
                pop(stack, *kind)?;
                push(stack, kind.stored());
            }
            Operation::Increment(local, _) => {
                if types.locals.get(*local) != Some(&Some(ValueType::Ready(JavaType::Int))) {
                    return contradiction(position, "a variable has no value of this type");
                }
            }
            Operation::Convert(from, to) => {
                pop(stack, *from)?;
                push(stack, *to);
            }
            Operation::Compare(kind, _) => {
                pop(stack, *kind)?;
                pop(stack, *kind)?;
                push(stack, JavaType::Int);
            }
            Operation::If(condition, _) => match condition {
                Condition::Zero(_) => drop(pop(stack, Kind::Int)?),
                Condition::Null(_) => drop(pop(stack, Kind::Reference)?),
                Condition::Pair(_, kind) => {
                    pop(stack, *kind)?;
                    pop(stack, *kind)?;
                }
            },
            Operation::Switch { .. } => drop(pop(stack, Kind::Int)?),
            Operation::Return(kind) => {
                let expected = self.checker.result.map(|ty| kind_of(on_stack(ty.erased())));
                if *kind != expected {
                    return contradiction(position, "a method returns the wrong type");
                }
                if let Some(kind) = kind {
                    pop_ready(stack, *kind)?;
                }
                let has_this = |ty: &Option<ValueType>| *ty == Some(ValueType::This);
                if types.locals.iter().any(has_this) {
                    return contradiction(position, "a constructor calls no other one");
                }
            }
            Operation::GetStatic(field) => {
                let member = self.code.constants.member(*field).map_err(at)?;
                push(stack, self.field_type(&member, position)?);
            }
            Operation::PutStatic(field) => {
                let member = self.code.constants.member(*field).map_err(at)?;
                let ty = self.field_type(&member, position)?;
                pop(stack, kind_of(on_stack(ty)))?;
            }
            Operation::InvokeStatic(method)
            | Operation::InvokeVirtual(method)
            | Operation::InvokeSpecial(method) => {
                let member = self.code.constants.member(*method).map_err(at)?;
                let (parameters, result) = self.method_types(&member, position)?;
                for ty in parameters.into_iter().rev() {
                    pop_ready(stack, kind_of(on_stack(ty)))?;
                }
                let is_constructor = member.name == "<init>";
                match &self.instructions[index].operation {
                    Operation::InvokeStatic(_) => {}
                    Operation::InvokeSpecial(_) if is_constructor => {
                        let object = pop(stack, Kind::Reference)?;
                        let ty = match object {
                            ValueType::New(creation) => self.created_type(creation)?,
                            ValueType::This => self.checker.classes.raw_type(self.checker.class),
                            ValueType::Ready(_) => {
                                return contradiction(position, "a constructor runs twice");
                            }
                        };
                        let locals = types.locals.iter_mut().flatten();
                        for value in locals.chain(stack.iter_mut()) {
                            if *value == object {
                                *value = ValueType::Ready(ty);
                            }
                        }
                    }
                    _ => {
                        pop_ready(stack, Kind::Reference)?;
                    }
                }
                if is_constructor
                    != (matches!(
                        self.instructions[index].operation,
                        Operation::InvokeSpecial(_)
                    ) && is_constructor)
                    || is_constructor && result.is_some()
                {
                    return contradiction(position, "a constructor is not called like one");
                }
                if let Some(result) = result {
                    push(stack, result);
                }
            }
            Operation::GetField(field) => {
                let member = self.code.constants.member(*field).map_err(at)?;
                pop_ready(stack, Kind::Reference)?;
                push(stack, self.field_type(&member, position)?);
            }
            Operation::PutField(field) => {
                let member = self.code.constants.member(*field).map_err(at)?;
                let ty = self.field_type(&member, position)?;
                pop_ready(stack, kind_of(on_stack(ty)))?;
                if let ValueType::New(_) = pop(stack, Kind::Reference)? {
                    return contradiction(
                        position,
                        "an object is used before its constructor has run",
                    );
                }
            }
            Operation::New(_) => {
                let created = ValueType::New(index);
                // In a loop, this replaces an object that was never completed.
                if stack.contains(&created) {
                    return contradiction(position, "an object is never completed");
                }
                for local in &mut types.locals {
                    if *local == Some(created) {
                        *local = None;
                    }
                }
                self.created_type(index)?;
                stack.push(created);
            }
            Operation::NewArray(element) => {
                pop(stack, Kind::Int)?;
                push(stack, self.array_of(*element, position)?);
            }
            Operation::NewReferenceArray(class) => {
                pop(stack, Kind::Int)?;
                let element = self.class_constant(*class, position)?;
                push(stack, self.array_of(element, position)?);
            }
            Operation::NewArrays(class, count) => {
                for _ in 0..*count {
                    pop(stack, Kind::Int)?;
                }
                let ty = self.class_constant(*class, position)?;
                let mut element = Some(ty);
                for _ in 0..*count {
                    element = element.and_then(JavaType::element);
                }
                if element.is_none() {
                    return contradiction(position, "an array has too few dimensions");
                }
                push(stack, ty);
            }
            Operation::Length => {
                let array = pop_ready(stack, Kind::Reference)?;
                if array != JavaType::Null && array.element().is_none() {
                    return contradiction(position, "a value has the wrong type");
                }
                push(stack, JavaType::Int);
            }
            Operation::LoadElement(element) => {
                pop(stack, Kind::Int)?;
                let array = pop_ready(stack, Kind::Reference)?;
                push(stack, Self::element(array, *element, position)?);
            }
            Operation::StoreElement(element) => {
                pop_ready(stack, kind_of(on_stack(*element)))?;
                pop(stack, Kind::Int)?;
                let array = pop_ready(stack, Kind::Reference)?;
                Self::element(array, *element, position)?;
            }
            Operation::Cast(class) => {
                pop_ready(stack, Kind::Reference)?;
                push(stack, self.class_constant(*class, position)?);
            }
            Operation::InstanceOf(_) => {
                pop_ready(stack, Kind::Reference)?;
                push(stack, JavaType::Int);
            }
            Operation::Lock(_) => drop(pop_ready(stack, Kind::Reference)?),
            Operation::Throw => {
                let ty = pop_ready(stack, Kind::Reference)?;
                if !ty.widens_to(self.checker.throwable()) {
                    return contradiction(position, "something else than an exception is thrown");
                }
            }
        }
        let size = types.stack.iter();
        let size: usize = size.map(|ty| 1 + usize::from(ty.kind().is_wide())).sum();
        if size > self.code.maximum_stack {
            return contradiction(position, "the stack is larger than allowed");
        }
        Ok(())
    }

    /// The type that a constant names.
    fn class_constant(&self, index: u16, position: Position) -> Result<JavaType> {
        let name = self.code.constants.class(index);
        let name = name.and_then(|name| reference_type(&name, position));
        let name = name.map_err(|problem| problem.at(position))?;
        Ok(self.checker.resolve(&name)?.erased())
    }

    /// The type of the object that an instruction creates.
    fn created_type(&self, instruction: usize) -> Result<JavaType> {
        let position = self.position(instruction);
        match self.instructions[instruction].operation {
            Operation::New(class) => match self.class_constant(class, position)? {
                JavaType::Array(..) => contradiction(position, "an array is created as an object"),
                ty => Ok(ty),
            },
            _ => contradiction(position, "an object was not created"),
        }
    }

    fn array_of(&self, element: JavaType, position: Position) -> Result<JavaType> {
        match element.array() {
            Some(array) => Ok(array),
            None => position.unsupported("arrays with this many dimensions"),
        }
    }

    /// The type of the elements of an array, given the one that an instruction expects. Those of
    /// `null` have that type as well.
    fn element(array: JavaType, expected: JavaType, position: Position) -> Result<JavaType> {
        match array.element() {
            None if array == JavaType::Null => Ok(if expected == OBJECT {
                JavaType::Null
            } else {
                expected
            }),
            Some(element)
                if element == expected
                    || element.is_reference() && expected == OBJECT
                    || element == JavaType::Boolean && expected == JavaType::Byte =>
            {
                Ok(element)
            }
            _ => contradiction(position, "a value has the wrong type"),
        }
    }

    fn field_type(&self, member: &Member, position: Position) -> Result<JavaType> {
        let ty = field_type(&member.descriptor, position);
        let ty = ty.map_err(|problem| problem.at(position))?;
        Ok(self.checker.resolve(&ty)?.erased())
    }

    fn method_types(
        &self,
        member: &Member,
        position: Position,
    ) -> Result<(Vec<JavaType>, Option<JavaType>)> {
        let types = method_types(&member.descriptor, position);
        let (parameters, result) = types.map_err(|problem| problem.at(position))?;
        let resolve = |ty| Ok(self.checker.resolve(ty)?.erased());
        let parameters: Result<_> = parameters.iter().map(resolve).collect();
        Ok((parameters?, result.as_ref().map(resolve).transpose()?))
    }

    // Statements

    /// Adds the code of a block and of all that can only be reached through it.
    fn blocks(&mut self, block: usize, body: &mut Vec<hir::Statement>, depth: usize) -> Result<()> {
        let mut next = Some(block);
        while let Some(block) = next {
            next = self.with_loop(block, body, depth)?;
        }
        Ok(())
    }

    fn nested(&mut self, block: usize, depth: usize) -> Result<Vec<hir::Statement>> {
        let mut body = Vec::new();
        self.blocks(block, &mut body, depth + 1)?;
        Ok(body)
    }

    /// Adds a block, with the loop if it begins one. Returns the block to add after it, which
    /// saves nesting that one.
    fn with_loop(
        &mut self,
        block: usize,
        body: &mut Vec<hir::Statement>,
        depth: usize,
    ) -> Result<Option<usize>> {
        let after = self.flow.blocks[block].after_loop.clone();
        self.before(&after, body, depth, |translator, body, depth| {
            let followers = translator.flow.blocks[block].followers.clone();
            let inner = |translator: &mut Self, body: &mut Vec<_>, depth| {
                translator.before(&followers, body, depth, |translator, body, depth| {
                    translator.block(block, body, depth)
                })
            };
            if !translator.flow.blocks[block].is_loop {
                return inner(translator, body, depth);
            }
            let mut repeated = Vec::new();
            if let Some(next) = inner(translator, &mut repeated, depth + 1)? {
                translator.blocks(next, &mut repeated, depth + 1)?;
            }
            body.push(hir::Statement::Loop(hir::Loop {
                id: translator.loops[block],
                condition: None,
                is_condition_last: false,
                body: repeated,
                update: Vec::new(),
            }));
            Ok(None)
        })
    }

    /// Adds statements that can jump to each of several blocks, and those blocks except for the
    /// last one, which is returned. Without any, returns what the statements do.
    fn before(
        &mut self,
        labels: &[usize],
        body: &mut Vec<hir::Statement>,
        depth: usize,
        add: impl FnOnce(&mut Self, &mut Vec<hir::Statement>, usize) -> Result<Option<usize>>,
    ) -> Result<Option<usize>> {
        let innermost = depth + labels.len();
        if innermost > MAXIMUM_DEPTH {
            return self.start.unsupported("bytecode nested this deeply");
        }
        if labels.is_empty() {
            return add(self, body, depth);
        }
        let mut statements = Vec::new();
        let mut next = add(self, &mut statements, innermost)?;
        for (index, &label) in labels.iter().enumerate() {
            let depth = innermost - index;
            if let Some(next) = next {
                self.blocks(next, &mut statements, depth)?;
            }
            statements = vec![labelled(self.labels[label], statements)];
            next = Some(label);
        }
        body.append(&mut statements);
        Ok(next)
    }

    /// Where control goes from one block to another.
    fn next(&self, from: usize, to: usize) -> Next {
        if self.flow.is_back(from, to) {
            Next::Jump(hir::Statement::Continue(self.loops[to]))
        } else if self.flow.blocks[to].is_labelled {
            Next::Jump(hir::Statement::Break(self.labels[to]))
        } else {
            Next::Inline(to)
        }
    }

    /// Adds the instructions of a block. Returns the block that follows, unless there is none or
    /// it is elsewhere.
    fn block(
        &mut self,
        block: usize,
        body: &mut Vec<hir::Statement>,
        depth: usize,
    ) -> Result<Option<usize>> {
        // Without types, another block has failed before.
        let Some(mut types) = self.types[block].clone() else {
            body.push(hir::Statement::Unreachable);
            return Ok(None);
        };
        let range = self.flow.blocks[block].instructions.clone();
        let last = range.end - 1;
        let has_jump = is_jump(&self.instructions[last].operation);
        let mut statements = Vec::new();
        let mut has_failed = false;
        for index in range.start..range.end - usize::from(has_jump) {
            let before = types.clone();
            let mut result = self.apply(index, &mut types);
            if result.is_ok() {
                result = self.instruction(index, &before, &mut statements);
            }
            if let Err(error) = result {
                self.fail(&error, &mut statements)?;
                has_failed = true;
                break;
            }
        }
        let handlers = self.flow.blocks[block].handlers.clone();
        if handlers.is_empty() || statements.is_empty() {
            body.append(&mut statements);
        } else {
            let handled = self.handled(block, &handlers, statements, depth)?;
            body.push(handled);
        }
        if has_failed {
            return Ok(None);
        }
        if has_jump {
            let before = types.clone();
            if let Err(error) = self.apply(last, &mut types) {
                self.fail(&error, body)?;
                return Ok(None);
            }
            return self.jump(block, last, &before, body, depth);
        }
        let is_open = self.instructions[range.end - 1].operation.continues();
        if !is_open {
            return Ok(None);
        }
        let next = self.flow.block_at(range.end);
        Ok(self.follow(self.next(block, next), body))
    }

    /// Creates the statement that leads exceptions to the handlers for them.
    fn handled(
        &mut self,
        block: usize,
        handlers: &[usize],
        body: Vec<hir::Statement>,
        depth: usize,
    ) -> Result<hir::Statement> {
        let throwable = self.checker.throwable();
        let exception = self.checker.new_local("exception", throwable, true);
        let value = expression(throwable.nir(), hir::ExpressionKind::Local(exception));
        let mut handler = Vec::new();
        let mut catches_all = false;
        for &number in handlers {
            let mut statements = vec![self.write(Place::Stack(0), Kind::Reference, value.clone())];
            match self.next(block, self.flow.handler_block(number)) {
                Next::Jump(statement) => statements.push(statement),
                Next::Inline(block) => statements.extend(self.nested(block, depth + 1)?),
            }
            match self.caught[number].filter(|&class| class != throwable) {
                Some(class) => {
                    let value = Box::new(value.clone());
                    let kind = hir::ExpressionKind::InstanceOf(class.heap_type(), value);
                    handler.push(hir::Statement::If {
                        condition: expression(Type::Bool, kind),
                        then_body: statements,
                        else_body: Vec::new(),
                    });
                }
                None => {
                    handler.append(&mut statements);
                    catches_all = true;
                    break;
                }
            }
        }
        if !catches_all {
            handler.push(hir::Statement::Throw(value));
        }
        Ok(hir::Statement::Try(Box::new(hir::Try {
            body,
            exception,
            handler,
        })))
    }

    fn follow(&self, next: Next, body: &mut Vec<hir::Statement>) -> Option<usize> {
        match next {
            Next::Inline(block) => Some(block),
            Next::Jump(statement) => {
                body.push(statement);
                None
            }
        }
    }

    /// Ends the program because of something unsupported, unless that is an error.
    fn fail(&mut self, error: &JavaError, body: &mut Vec<hir::Statement>) -> Result<()> {
        if !self.is_tolerant {
            return Err(error.clone());
        }
        body.extend(self.checker.unsupported(error));
        Ok(())
    }

    /// Adds the instruction at the end of a block that decides where to continue.
    fn jump(
        &mut self,
        block: usize,
        index: usize,
        types: &Types,
        body: &mut Vec<hir::Statement>,
        depth: usize,
    ) -> Result<Option<usize>> {
        match self.instructions[index].operation.clone() {
            Operation::If(condition, target) => {
                let condition = self.condition(condition, types, self.position(index))?;
                let target = self.flow.block_at(target);
                let other = self.flow.block_at(index + 1);
                if target == other {
                    return Ok(self.follow(self.next(block, other), body));
                }
                let next = [self.next(block, target), self.next(block, other)];
                // Neither reaches its end, so one of them can follow instead of being nested. That
                // is the larger one, which limits how deep this gets.
                let size = |next: &Next| match next {
                    Next::Jump(_) => 0,
                    Next::Inline(block) => self.flow.blocks[*block].size,
                };
                let is_target_last = size(&next[0]) > size(&next[1]);
                let [then_next, else_next] = next;
                let (nested, last) = if is_target_last {
                    (else_next, then_next)
                } else {
                    (then_next, else_next)
                };
                let nested = match nested {
                    Next::Jump(statement) => vec![statement],
                    Next::Inline(block) => self.nested(block, depth)?,
                };
                let (then_body, else_body) = if is_target_last {
                    (Vec::new(), nested)
                } else {
                    (nested, Vec::new())
                };
                body.push(hir::Statement::If {
                    condition,
                    then_body,
                    else_body,
                });
                Ok(self.follow(last, body))
            }
            Operation::Switch { cases, default } => {
                let value = self.read(Place::Stack(types.stack.len() - 1), Kind::Int);
                let default = self.flow.block_at(default);
                let mut targets = vec![(default, Vec::new())];
                let mut positions = HashMap::from([(default, 0)]);
                for (label, target) in cases {
                    let target = self.flow.block_at(target);
                    let position = *positions.entry(target).or_insert_with(|| {
                        targets.push((target, Vec::new()));
                        targets.len() - 1
                    });
                    // Those of the default need no comparison.
                    if position > 0 {
                        targets[position].1.push(Value::I32(label));
                    }
                }
                let mut choices = Vec::new();
                for (target, labels) in targets {
                    let body = match self.next(block, target) {
                        Next::Jump(statement) => vec![statement],
                        Next::Inline(block) => self.nested(block, depth)?,
                    };
                    choices.push(hir::Case {
                        labels,
                        is_default: target == default,
                        body,
                    });
                }
                body.push(hir::Statement::Switch(hir::Switch {
                    id: self.checker.new_target_id(),
                    value,
                    cases: choices,
                }));
                Ok(None)
            }
            Operation::Jump(target) => {
                let target = self.flow.block_at(target);
                Ok(self.follow(self.next(block, target), body))
            }
            _ => unreachable!("only jumps are given"),
        }
    }

    fn condition(
        &mut self,
        condition: Condition,
        types: &Types,
        position: Position,
    ) -> Result<hir::Expression> {
        let top = types.stack.len() - 1;
        let (op, left, right) = match condition {
            Condition::Zero(op) => {
                let zero = (JavaType::Int, constant(Value::I32(0)));
                (
                    op,
                    (JavaType::Int, self.read(Place::Stack(top), Kind::Int)),
                    zero,
                )
            }
            Condition::Null(op) => {
                let value = self.read(Place::Stack(top), Kind::Reference);
                (op, (OBJECT, value), (OBJECT, constant(OBJECT.zero())))
            }
            Condition::Pair(op, kind) => {
                let left = self.read(Place::Stack(top - 1), kind);
                let right = self.read(Place::Stack(top), kind);
                (op, (kind.stored(), left), (kind.stored(), right))
            }
        };
        Ok(self.checker.binary(position, op, left, right)?.1)
    }

    /// Adds an instruction that is not a jump, given the types before it.
    fn instruction(
        &mut self,
        index: usize,
        types: &Types,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = self.position(index);
        let at = |problem: Problem| problem.at(position);
        let height = types.stack.len();
        // Where a value is, given how many are above it.
        let from_top = |above: usize| Place::Stack(height - 1 - above);
        let (kind, taken, value) = match self.instructions[index].operation.clone() {
            Operation::Nothing => return Ok(()),
            Operation::Unsupported(feature) => return position.unsupported(feature),
            Operation::Null => (Kind::Reference, 0, constant(OBJECT.zero())),
            Operation::Int(value) => (Kind::Int, 0, constant(Value::I32(value))),
            Operation::Long(value) => (Kind::Long, 0, constant(Value::I64(value))),
            Operation::Float(value) => (Kind::Float, 0, constant(Value::F32(value))),
            Operation::Double(value) => (Kind::Double, 0, constant(Value::F64(value))),
            Operation::Constant(index) => match self.code.constants.get(index).map_err(at)? {
                Constant::Integer(value) => (Kind::Int, 0, constant(Value::I32(*value))),
                Constant::Long(value) => (Kind::Long, 0, constant(Value::I64(*value))),
                Constant::Float(value) => (Kind::Float, 0, constant(Value::F32(*value))),
                Constant::Double(value) => (Kind::Double, 0, constant(Value::F64(*value))),
                Constant::String(text) => {
                    let units = self.code.constants.units(*text).map_err(at)?;
                    (Kind::Reference, 0, string(units))
                }
                Constant::Class(name) => {
                    let name = self.code.constants.text(*name);
                    let name = name.and_then(|name| reference_type(&name, position));
                    let (_, value) = self.checker.class_literal(Some(&name.map_err(at)?))?;
                    (Kind::Reference, 0, value)
                }
                _ => return contradiction(position, "a constant is of the wrong kind"),
            },
            Operation::Load(kind, local) => (kind, 0, self.read(Place::Local(local), kind)),
            Operation::Store(kind, local) => {
                let value = self.read(from_top(0), kind);
                body.push(self.write(Place::Local(local), kind, value));
                return Ok(());
            }
            Operation::Stack(operation) => {
                self.rearrange(operation, types, body);
                return Ok(());
            }
            Operation::Binary(op, kind) => {
                let is_shift = matches!(
                    op,
                    BinaryOp::ShiftLeft | BinaryOp::ShiftRight | BinaryOp::ShiftRightUnsigned
                );
                let right_kind = if is_shift { Kind::Int } else { kind };
                let left = (kind.stored(), self.read(from_top(1), kind));
                let right = (right_kind.stored(), self.read(from_top(0), right_kind));
                self.checker.classes.note_call(position);
                let (_, mut value) = self.checker.binary(position, op, left, right)?;
                value.location = self.location(position);
                (kind, 2, value)
            }
            Operation::Negate(kind) => {
                let value = self.read(from_top(0), kind);
                let value = unary(position, UnaryOp::Minus, kind.stored(), value)?;
                (kind, 1, value.1)
            }
            Operation::Increment(local, by) => {
                let value = (JavaType::Int, self.read(Place::Local(local), Kind::Int));
                let by = (JavaType::Int, constant(Value::I32(by)));
                let (_, value) = self.checker.binary(position, BinaryOp::Add, value, by)?;
                body.push(self.write(Place::Local(local), Kind::Int, value));
                return Ok(());
            }
            Operation::Convert(from, to) => {
                let value = self.read(from_top(0), from);
                let value = Self::widen(convert(value, from.stored(), to), to);
                (kind_of(on_stack(to)), 1, value)
            }
            Operation::Compare(kind, unordered) => {
                let left = self.read(from_top(1), kind);
                let right = self.read(from_top(0), kind);
                let value = self.comparison(kind, &left, &right, unordered, position)?;
                (Kind::Int, 2, value)
            }
            Operation::Return(kind) => {
                self.checker.has_returned = true;
                let statement = match (self.exit, kind, self.checker.result) {
                    (Some(exit), ..) => hir::Statement::Break(exit),
                    (None, Some(kind), Some(result)) => {
                        let value = self.read(from_top(0), kind);
                        let from = types.stack[height - 1];
                        let value = self.narrow(value, from, result.erased(), position)?;
                        let mut value = as_type(value, result);
                        if self.lock.is_some() {
                            value = self.checker.hold(result, value, body);
                        }
                        hir::Statement::Return(Some(value))
                    }
                    _ => hir::Statement::Return(None),
                };
                if let Some(lock) = self.lock.clone() {
                    body.push(self.checker.lock(false, lock));
                }
                body.push(statement);
                return Ok(());
            }
            Operation::GetStatic(field) => {
                let member = self.code.constants.member(field).map_err(at)?;
                let (ty, value) = self.get_static(&member, position)?;
                (kind_of(on_stack(ty)), 0, Self::widen(value, ty))
            }
            Operation::PutStatic(field) => {
                let member = self.code.constants.member(field).map_err(at)?;
                let from = types.stack[height - 1];
                let value = self.read(from_top(0), from.kind());
                body.extend(self.put_static(&member, value, from, position)?);
                return Ok(());
            }
            Operation::InvokeStatic(method) => {
                let member = self.code.constants.member(method).map_err(at)?;
                return self.invoke(&member, Call::Static, types, position, body);
            }
            Operation::InvokeVirtual(method) => {
                let member = self.code.constants.member(method).map_err(at)?;
                return self.invoke(&member, Call::Virtual, types, position, body);
            }
            Operation::InvokeSpecial(method) => {
                let member = self.code.constants.member(method).map_err(at)?;
                if member.name == "<init>" {
                    return self.construct(&member, types, position, body);
                }
                return self.invoke(&member, Call::Special, types, position, body);
            }
            Operation::GetField(field) => {
                let member = self.code.constants.member(field).map_err(at)?;
                let from = types.stack[height - 1];
                let (object, field, ty) =
                    self.object_field(&member, from_top(0), from, position)?;
                self.check_null(&object, position, body)?;
                let kind = hir::ExpressionKind::GetField(Box::new(object), field);
                let value = Self::widen(expression(ty.nir(), kind), ty);
                (kind_of(on_stack(ty)), 1, value)
            }
            Operation::PutField(field) => {
                let member = self.code.constants.member(field).map_err(at)?;
                let object = types.stack[height - 2];
                let (object, field, ty) =
                    self.object_field(&member, from_top(1), object, position)?;
                let from = types.stack[height - 1];
                let value = self.read(from_top(0), from.kind());
                let value = Box::new(self.narrow(value, from, ty, position)?);
                self.check_null(&object, position, body)?;
                let kind = hir::ExpressionKind::SetField(Box::new(object), field, value);
                body.push(hir::Statement::Expression(expression(ty.nir(), kind)));
                return Ok(());
            }
            Operation::New(_) => {
                let ty = self.created_type(index)?;
                let JavaType::Class(class) = ty else {
                    // Strings cannot change, so there is none before the constructor runs.
                    let null = constant(OBJECT.zero());
                    body.push(self.write(Place::Stack(height), Kind::Reference, null));
                    return Ok(());
                };
                let class = ClassIndex(class.index as usize);
                let source = self.checker.classes.list[class.0].source;
                if source.is_abstract {
                    return contradiction(position, "an object of an abstract class is created");
                }
                if source.is_inner || source.is_in_method() {
                    return position.unsupported(format!("creating objects of {ty} in bytecode"));
                }
                self.checker.classes.note_call(position);
                self.checker.classes.note_created(class);
                body.extend(self.checker.initialization(class));
                let object = hir::ExpressionKind::NewObject(ty.heap_type());
                (Kind::Reference, 0, expression(ty.nir(), object))
            }
            Operation::NewArray(_) | Operation::NewReferenceArray(_) => {
                let ty = match self.instructions[index].operation {
                    Operation::NewReferenceArray(class) => self.class_constant(class, position)?,
                    Operation::NewArray(element) => element,
                    _ => OBJECT,
                };
                let array = self.array_of(ty, position)?;
                let length = self.read(from_top(0), Kind::Int);
                let mut value = self.checker.array_of_length(array, length, position)?;
                value.location = self.location(position);
                (Kind::Reference, 1, value)
            }
            Operation::NewArrays(class, count) => {
                let ty = self.class_constant(class, position)?;
                let lengths: Vec<_> = (0..count)
                    .rev()
                    .map(|above| self.read(from_top(above), Kind::Int))
                    .collect();
                let mut array = ty;
                for length in &lengths {
                    let mut check = self.checker.check_length(array, length);
                    self.locate(&mut check, position);
                    body.push(check);
                    array = array.element().unwrap_or(array);
                }
                (Kind::Reference, count, self.checker.allocate(ty, &lengths))
            }
            Operation::Length => {
                let array = self.array(from_top(0), types.stack[height - 1], position, body)?;
                let length = array.map_or(constant(Value::I32(0)), array_length);
                (Kind::Int, 1, length)
            }
            Operation::LoadElement(expected) => {
                let from = types.stack[height - 2];
                let ty = Self::element(from.ready(position)?, expected, position)?;
                let kind = kind_of(on_stack(ty));
                let value = match self.array(from_top(1), from, position, body)? {
                    Some(array) => {
                        let index = self.read(from_top(0), Kind::Int);
                        self.check_element(&array, &index, position, body)?;
                        Self::widen(array_get(array, index, ty), ty)
                    }
                    None => constant(kind.stored().zero()),
                };
                (kind, 2, value)
            }
            Operation::StoreElement(expected) => {
                let from = types.stack[height - 3];
                let mut ty = Self::element(from.ready(position)?, expected, position)?;
                let Some(mut array) = self.array(from_top(2), from, position, body)? else {
                    return Ok(());
                };
                let index = self.read(from_top(1), Kind::Int);
                self.check_element(&array, &index, position, body)?;
                let from = types.stack[height - 1];
                let value = self.read(from_top(0), from.kind());
                // Whether an array can hold an object is only known when the program runs.
                if ty.is_reference() && !from.ready(position)?.widens_to(ty) {
                    ty = OBJECT;
                    array = as_type(array, self.array_of(OBJECT, position)?);
                }
                let value = self.narrow(value, from, ty, position)?;
                if let Some(mut check) = self.checker.check_store(&array, &value, ty) {
                    self.locate(&mut check, position);
                    body.push(check);
                }
                let index = convert(index, JavaType::Int, JavaType::Long);
                body.push(array_set(array, index, value, ty));
                return Ok(());
            }
            Operation::Cast(class) => {
                let to = self.class_constant(class, position)?;
                let from = types.stack[height - 1].ready(position)?;
                if from.widens_to(to) {
                    return Ok(());
                }
                let value = self.read(from_top(0), Kind::Reference);
                let mut value = self.checker.checked_cast(value, OBJECT, to);
                self.locate_calls(&mut value, position);
                (Kind::Reference, 1, value)
            }
            Operation::InstanceOf(class) => {
                let ty = self.class_constant(class, position)?;
                let value = Box::new(self.read(from_top(0), Kind::Reference));
                let kind = hir::ExpressionKind::InstanceOf(ty.heap_type(), value);
                let value = Self::widen(expression(Type::Bool, kind), JavaType::Boolean);
                (Kind::Int, 1, value)
            }
            Operation::Lock(is_entry) => {
                let object = self.read(from_top(0), Kind::Reference);
                self.check_null(&object, position, body)?;
                body.push(self.checker.lock(is_entry, object));
                return Ok(());
            }
            Operation::Throw => {
                let value = self.read(from_top(0), Kind::Reference);
                self.check_null(&value, position, body)?;
                let value = as_type(value, self.checker.throwable());
                body.push(hir::Statement::Throw(value));
                return Ok(());
            }
            Operation::If(..) | Operation::Jump(_) | Operation::Switch { .. } => {
                unreachable!("jumps are handled elsewhere")
            }
        };
        body.push(self.write(Place::Stack(height - taken), kind, value));
        Ok(())
    }

    fn rearrange(
        &mut self,
        operation: StackOperation,
        types: &Types,
        body: &mut Vec<hir::Statement>,
    ) {
        let height = types.stack.len();
        let Some((count, order)) = rearrange(operation, &types.stack) else {
            return;
        };
        let first = height - count;
        // The values are first copied to places that are free, unless they already are where
        // they are needed.
        let free = first + count.max(order.len());
        let moved: Vec<_> = (0..).zip(order).filter(|(to, from)| to != *from).collect();
        for index in 0..count {
            if moved.iter().any(|(_, from)| **from == index) {
                let kind = types.stack[first + index].kind();
                let value = self.read(Place::Stack(first + index), kind);
                body.push(self.write(Place::Stack(free + index), kind, value));
            }
        }
        for (to, &from) in moved {
            let kind = types.stack[first + from].kind();
            let value = self.read(Place::Stack(free + from), kind);
            body.push(self.write(Place::Stack(first + to), kind, value));
        }
    }

    /// Compares two numbers. The result is negative, zero or positive, or `unordered` if one of
    /// them is not a number.
    fn comparison(
        &mut self,
        kind: Kind,
        left: &hir::Expression,
        right: &hir::Expression,
        unordered: i32,
        position: Position,
    ) -> Result<hir::Expression> {
        let mut result = constant(Value::I32(unordered));
        for (op, number) in [
            (BinaryOp::Equal, 0),
            (BinaryOp::Less, -1),
            (BinaryOp::Greater, 1),
        ] {
            let [left, right] = [left, right].map(|value| (kind.stored(), value.clone()));
            let (_, condition) = self.checker.binary(position, op, left, right)?;
            let choice = hir::ExpressionKind::Conditional(
                Box::new(condition),
                Box::new(constant(Value::I32(number))),
                Box::new(result),
            );
            result = expression(Type::I32, choice);
        }
        Ok(result)
    }

    // Arrays

    /// Reads an array and checks that it is not `null`. There is none if it always is.
    fn array(
        &mut self,
        place: Place,
        ty: ValueType,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<Option<hir::Expression>> {
        let value = self.read(place, Kind::Reference);
        self.check_null(&value, position, body)?;
        let ty = ty.ready(position)?;
        Ok((ty != JavaType::Null).then(|| as_type(value, ty)))
    }

    fn check_null(
        &self,
        value: &hir::Expression,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut check = self.checker.check_null(value)?;
        self.locate(&mut check, position);
        body.push(check);
        Ok(())
    }

    fn check_element(
        &self,
        array: &hir::Expression,
        index: &hir::Expression,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        for mut check in self.checker.check_element(array, index)? {
            self.locate(&mut check, position);
            body.push(check);
        }
        Ok(())
    }

    /// Sets the place in the source code of the calls in a check.
    fn locate(&self, check: &mut hir::Statement, position: Position) {
        match check {
            hir::Statement::If {
                then_body,
                else_body,
                ..
            } => {
                for statement in then_body.iter_mut().chain(else_body) {
                    self.locate(statement, position);
                }
            }
            hir::Statement::Expression(value) => value.location = self.location(position),
            _ => {}
        }
    }

    fn locate_calls(&self, value: &mut hir::Expression, position: Position) {
        if let hir::ExpressionKind::Sequence(statements, _) = &mut value.kind {
            for statement in statements {
                self.locate(statement, position);
            }
        }
    }

    // Members

    /// Finds a field of an object. Returns the object as one of the class that has the field, the
    /// position of the field there, and its type.
    fn object_field(
        &mut self,
        member: &Member,
        place: Place,
        from: ValueType,
        position: Position,
    ) -> Result<(hir::Expression, FieldIndex, JavaType)> {
        let JavaType::Class(owner) = self.owner(member, position)? else {
            return Self::missing(member, position);
        };
        let classes = self.checker.classes;
        let owner = ClassIndex(owner.index as usize);
        let Some((declaring, index)) = classes.find_field(owner, &member.name) else {
            return Self::missing(member, position);
        };
        let field = &classes.list[declaring.0].fields[index];
        if let Some(problem) = &field.problem {
            return Err(problem.clone());
        }
        let ty = field.ty.erased();
        let Some(number) = field.member else {
            return Self::missing(member, position);
        };
        if ty != self.field_type(member, position)? {
            return Self::missing(member, position);
        }
        let to = classes.raw_type(declaring);
        let value = self.read(place, Kind::Reference);
        let object = match from {
            // Inner classes set some of their own fields before anything else.
            ValueType::This if declaring == self.checker.class => as_type(value, to),
            from => self.narrow(value, from, to, position)?,
        };
        Ok((object, number, ty))
    }

    /// Adds the call of a constructor, for a new object or that of this constructor.
    fn construct(
        &mut self,
        member: &Member,
        types: &Types,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let classes = self.checker.classes;
        classes.note_call(position);
        let owner = self.owner(member, position)?;
        let (parameters, _) = self.method_types(member, position)?;
        let first = types.stack.len() - parameters.len();
        let mut arguments = Vec::new();
        for (index, &to) in (first..).zip(&parameters) {
            let from = types.stack[index];
            let value = self.read(Place::Stack(index), from.kind());
            arguments.push(self.narrow(value, from, to, position)?);
        }
        let place = Place::Stack(first - 1);
        let object = types.stack[first - 1];
        let is_expected = match object {
            ValueType::New(creation) => owner == self.created_type(creation)?,
            _ => {
                let own = &classes.list[self.checker.class.0];
                let is = |class: ClassIndex| owner == classes.raw_type(class);
                is(self.checker.class) || own.superclass.is_some_and(is)
            }
        };
        if !is_expected {
            return contradiction(position, "the constructor of another class is called");
        }
        let JavaType::Class(class) = owner else {
            let given = Given::Values(parameters, arguments);
            let (_, mut text) = self.checker.new_string(position, owner, given)?;
            text.location = self.location(position);
            let text = self.checker.hold(owner, text, body);
            let locals = (0..).map(Place::Local).zip(&types.locals);
            let locals = locals.filter_map(|(place, value)| Some((place, (*value)?)));
            let stack = types.stack[..first - 1].iter().copied();
            let places: Vec<_> = locals.chain((0..).map(Place::Stack).zip(stack)).collect();
            for (place, value) in places {
                if value == object {
                    body.push(self.write(place, Kind::Reference, text.clone()));
                }
            }
            return Ok(());
        };
        let value = as_type(self.read(place, Kind::Reference), owner);
        let class = ClassIndex(class.index as usize);
        if Some(class) == classes.in_library("Enum") {
            // The compiler sets these fields for enums in source code, too.
            for (name, value) in ["name", "ordinal"].into_iter().zip(arguments) {
                let (field, ty) = self.checker.enum_field(name);
                let object = Box::new(as_type(self.read(place, Kind::Reference), owner));
                let kind = hir::ExpressionKind::SetField(object, field, Box::new(value));
                body.push(hir::Statement::Expression(expression(ty.nir(), kind)));
            }
            return Ok(());
        }
        let info = &classes.list[class.0];
        let matches = |constructor: &&Method<'_>| {
            let declared = constructor.parameters.iter().map(|ty| ty.erased());
            declared.eq(parameters.iter().copied())
        };
        let Some(constructor) = info.constructors.iter().find(matches) else {
            return Self::missing(member, position);
        };
        if let Some(problem) = &constructor.problem {
            return Err(problem.clone());
        }
        if info.source.is_inner || info.source.is_in_method() {
            return position.unsupported(format!("creating objects of {owner} in bytecode"));
        }
        if !classes.needs_constructor(class) {
            return Ok(());
        }
        let declared = constructor.parameters.iter();
        let arguments = arguments.into_iter().zip(declared);
        let arguments = arguments.map(|(value, ty)| as_type(value, ty.erased()));
        let arguments = [value].into_iter().chain(arguments).collect();
        let mut call = self.checker.callee(class, constructor, arguments);
        call.location = self.location(position);
        body.push(hir::Statement::Expression(call));
        Ok(())
    }

    /// Creates an array of references with the given elements.
    fn collect(
        &mut self,
        elements: Vec<hir::Expression>,
        ty: JavaType,
        body: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        self.checker.classes.note_array(ty);
        let length = i64::try_from(elements.len()).unwrap_or(i64::MAX);
        let length = Box::new(constant(Value::I64(length)));
        let array = hir::ExpressionKind::NewArray(ty.heap_type(), length);
        let array = self.checker.hold(ty, expression(ty.nir(), array), body);
        let element = ty.element().unwrap_or(OBJECT);
        for (index, value) in (0..).zip(elements) {
            let index = constant(Value::I64(index));
            body.push(array_set(array.clone(), index, value, element));
        }
        array
    }

    /// Copies an array, which is what `clone` does.
    fn clone_array(
        &mut self,
        ty: JavaType,
        types: &Types,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let top = types.stack.len() - 1;
        let place = Place::Stack(top);
        let value = self.read(place, Kind::Reference);
        let value = self.narrow(value, types.stack[top], ty, position)?;
        self.check_null(&value, position, body)?;
        let is_reference = ty.element().is_some_and(JavaType::is_reference);
        let expected = if is_reference {
            self.array_of(OBJECT, position)?
        } else {
            ty
        };
        let classes = self.checker.classes;
        let arrays = classes.in_library("Arrays").unwrap_or(OBJECT_CLASS);
        let mut methods = classes.list[arrays.0].methods.iter();
        let method = methods.find(|method| {
            method.name == "$clone"
                && method.parameters.first().map(|ty| ty.erased()) == Some(expected)
        });
        let Some(method) = method else {
            return position.unsupported(format!("the method `clone` of {ty}"));
        };
        body.extend(self.checker.initialization(arrays));
        let mut call = self
            .checker
            .callee(arrays, method, vec![as_type(value, expected)]);
        call.location = self.location(position);
        body.push(self.write(place, Kind::Reference, call));
        Ok(())
    }

    /// The type that a field or method belongs to.
    fn owner(&self, member: &Member, position: Position) -> Result<JavaType> {
        let name = reference_type(&member.class, position);
        let name = name.map_err(|problem| problem.at(position))?;
        self.checker.resolve(&name)
    }

    fn missing<T>(member: &Member, position: Position) -> Result<T> {
        let class = member.class.replace('/', ".");
        let name = format!("`{class}.{}` ({})", member.name, member.descriptor);
        if member.class.starts_with("java/") {
            position.unsupported(name)
        } else {
            position.semantic(format!("{name} does not exist"))
        }
    }

    /// Finds a static field, by its class and position.
    fn static_field(&self, member: &Member, position: Position) -> Result<(ClassIndex, usize)> {
        let JavaType::Class(class) = self.owner(member, position)? else {
            return Self::missing(member, position);
        };
        let class = ClassIndex(class.index as usize);
        let classes = self.checker.classes;
        let Some((declaring, index)) = classes.find_field(class, &member.name) else {
            return Self::missing(member, position);
        };
        let field = &classes.list[declaring.0].fields[index];
        if let Some(problem) = &field.problem {
            return Err(problem.clone());
        }
        if !field.source.is_static || field.ty.erased() != self.field_type(member, position)? {
            return Self::missing(member, position);
        }
        Ok((declaring, index))
    }

    fn get_static(
        &self,
        member: &Member,
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        self.checker.classes.note_call(position);
        let (class, index) = self.static_field(member, position)?;
        let field = &self.checker.classes.list[class.0].fields[index];
        let ty = field.ty.erased();
        let kind = match (&field.constant, field.global) {
            (Some(value), _) => return Ok((ty, expression(field.ty.nir(), value.clone()))),
            (None, Some(global)) => hir::ExpressionKind::Global(global),
            (None, None) => return Self::missing(member, position),
        };
        let initialization = self.checker.initialization(class);
        let value = expression(field.ty.nir(), kind);
        Ok((ty, sequence(initialization.into_iter().collect(), value)))
    }

    fn put_static(
        &mut self,
        member: &Member,
        value: hir::Expression,
        from: ValueType,
        position: Position,
    ) -> Result<Vec<hir::Statement>> {
        self.checker.classes.note_call(position);
        let (class, index) = self.static_field(member, position)?;
        let field = &self.checker.classes.list[class.0].fields[index];
        let Some(global) = field.global.filter(|_| !member.class.starts_with("java/")) else {
            return position.semantic(format!("the field `{}` is final", member.name));
        };
        let ty = field.ty;
        let value = self.narrow(value, from, ty.erased(), position)?;
        let kind = hir::ExpressionKind::AssignGlobal(global, Box::new(value));
        let mut statements: Vec<_> = self.checker.initialization(class).into_iter().collect();
        statements.push(hir::Statement::Expression(expression(ty.nir(), kind)));
        Ok(statements)
    }

    /// Adds a call, except of a constructor. Its arguments are on the stack, above the object if
    /// there is one.
    fn invoke(
        &mut self,
        member: &Member,
        kind: Call,
        types: &Types,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let classes = self.checker.classes;
        let is_static = kind == Call::Static;
        classes.note_call(position);
        let owner = self.owner(member, position)?;
        let (parameters, result) = self.method_types(member, position)?;
        // The names of methods that only the library itself can use.
        if member.name.starts_with('$') && member.class.starts_with("java/") {
            return Self::missing(member, position);
        }
        // The library has methods of strings as static ones, which take the string first.
        let mut expected = parameters.clone();
        let (class, is_text) = match owner {
            JavaType::Class(class) => (ClassIndex(class.index as usize), false),
            JavaType::String => {
                let name = if is_static {
                    "String"
                } else {
                    expected.insert(0, JavaType::String);
                    "$String"
                };
                (classes.in_library(name).unwrap_or(OBJECT_CLASS), !is_static)
            }
            JavaType::Array(..) if member.name == "clone" && parameters.is_empty() => {
                return self.clone_array(owner, types, position, body);
            }
            _ => (OBJECT_CLASS, false),
        };
        let candidates = classes.methods(class, &member.name);
        let matches = |&(class, index): &(ClassIndex, usize)| {
            let method = classes.method((class, index));
            let parameters = method.parameters.iter().map(|ty| ty.erased());
            method.is_static == (is_static || is_text)
                && parameters.eq(expected.iter().copied())
                && method.result.is_some() == result.is_some()
        };
        // Where Java has a method for each number of arguments, such as `List.of`, the library has
        // one that takes any number.
        let collects = |&(class, index): &(ClassIndex, usize)| {
            let method = classes.method((class, index));
            let parameters: Vec<_> = method.parameters.iter().map(|ty| ty.erased()).collect();
            let Some((array, fixed)) = parameters.split_last() else {
                return false;
            };
            method.is_variable
                && method.is_static
                && is_static
                && classes.list[class.0].is_library
                && expected.starts_with(fixed)
                && expected[fixed.len()..].iter().all(|ty| {
                    let element = array.element();
                    ty.is_reference() && element.is_some_and(|element| ty.widens_to(element))
                })
        };
        let exact = candidates.iter().copied().find(matches);
        let Some(found) = exact.or_else(|| candidates.iter().copied().find(collects)) else {
            return Self::missing(member, position);
        };
        let method = classes.method(found);
        if let Some(problem) = &method.problem {
            return Err(problem.clone());
        }
        if found.0 == OBJECT_CLASS && method.name == "clone" {
            return position.unsupported("the method `Object.clone`");
        }

        let height = types.stack.len();
        let first = height - parameters.len();
        let mut arguments = Vec::new();
        for (index, &to) in (first..).zip(&parameters) {
            let from = types.stack[index];
            let value = self.read(Place::Stack(index), from.kind());
            arguments.push(self.narrow(value, from, to, position)?);
        }
        if exact.is_none()
            && let Some((array, fixed)) = method.parameters.split_last()
        {
            let rest = arguments.split_off(fixed.len());
            arguments.push(self.collect(rest, array.erased(), body));
        }
        let hidden = expected.len() - parameters.len();
        let declared = method.parameters[hidden..].iter();
        let mut arguments: Vec<_> = arguments
            .into_iter()
            .zip(declared)
            .map(|(value, ty)| as_type(value, ty.erased()))
            .collect();
        let mut bottom = first;
        let mut call = if is_static {
            body.extend(self.checker.initialization(found.0));
            self.checker.callee(found.0, method, arguments)
        } else {
            bottom -= 1;
            let from = types.stack[bottom];
            let object = self.read(Place::Stack(bottom), Kind::Reference);
            let object = self.narrow(object, from, owner.erased(), position)?;
            let object = self.checker.hold(owner.erased(), object, body);
            self.check_null(&object, position, body)?;
            if kind == Call::Special && method.is_abstract {
                return contradiction(position, "an abstract method is called directly");
            }
            if is_text {
                arguments.insert(0, object);
                self.checker.callee(found.0, method, arguments)
            } else if method.is_private() || kind == Call::Special {
                self.checker
                    .direct_call(found, object, arguments, &method.parameters)
            } else {
                self.checker.virtual_call(class, found, object, arguments)
            }
        };
        call.location = self.location(position);
        let (Some(result), Some(declared)) = (result, method.result) else {
            body.push(hir::Statement::Expression(call));
            return Ok(());
        };
        let declared = declared.erased();
        if result.is_reference() != declared.is_reference()
            || (!result.is_reference() && result != declared)
        {
            return Self::missing(member, position);
        }
        // The library does not always name the exact type.
        let value = if !result.is_reference() || declared.widens_to(result) {
            call
        } else {
            self.checker.checked_cast(call, declared, result)
        };
        let kind = kind_of(on_stack(result));
        let value = Self::widen(value, result);
        body.push(self.write(Place::Stack(bottom), kind, value));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_values_count_as_two() {
        use StackOperation as Stack;
        const I: ValueType = ValueType::Ready(JavaType::Int);
        const L: ValueType = ValueType::Ready(JavaType::Long);
        let cases: [(_, &[_], Option<Rearranged>); 9] = [
            (Stack::Pop, &[L], None),
            (Stack::Pop2, &[I, L], Some((1, &[]))),
            (Stack::Pop2, &[L, I], None),
            (Stack::DuplicateBelow1, &[I], None),
            (Stack::DuplicateBelow2, &[L, I], Some((2, &[1, 0, 1]))),
            (Stack::Duplicate2Below1, &[I, L], Some((2, &[1, 0, 1]))),
            (
                Stack::Duplicate2Below2,
                &[L, I, I],
                Some((3, &[1, 2, 0, 1, 2])),
            ),
            (
                Stack::Duplicate2Below2,
                &[I, I, L],
                Some((3, &[2, 0, 1, 2])),
            ),
            (Stack::Swap, &[], None),
        ];
        for (operation, stack, expected) in cases {
            assert_eq!(
                rearrange(operation, stack),
                expected,
                "{operation:?} {stack:?}"
            );
        }
    }
}
