//! Turns the instructions of a method into HIR.
//!
//! Each place on the operand stack becomes a variable, and so does each local variable of the
//! bytecode, once for each kind of value that it has. Every block finds its values there, however
//! it is reached. The types of all values are determined first, without trusting what the class
//! file says about them.

use std::collections::{BTreeSet, HashMap};

use neon_hir as hir;
use neon_hir::{LocalId, LoopId};
use neon_nir::{Constant as Value, ConvertOp, SourceLocation, Type};

use crate::ast::{BinaryOp, UnaryOp};
use crate::check::{MethodChecker, Result};
use crate::classes::{ClassIndex, OBJECT_CLASS};
use crate::error::{JavaError, Position};
use crate::types::{JavaType, OBJECT};
use crate::values::{as_type, compare, constant, convert, expression, sequence, string, unary};

use super::class_file::{Code, Constant, Member, Problem};
use super::declare::{field_type, method_types, reference_type};
use super::flow::{Flow, is_jump};
use super::instructions::{Condition, Instruction, Kind, Operation, StackOperation, decode};

/// How deeply statements may be nested. Later stages recurse this deeply.
const MAXIMUM_DEPTH: usize = 200;

/// The type of a value: that of a kind of number, or any type of reference.
type ValueType = JavaType;

fn kind_of(ty: ValueType) -> Kind {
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
fn on_stack(ty: JavaType) -> ValueType {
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
        Some(kind_of(stack[index]).is_wide())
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
    /// Translates the body of a static method, whose parameters are declared, or of the code that
    /// initializes a class.
    pub(crate) fn compiled(
        &mut self,
        code: &'a Code,
        start: Position,
    ) -> Result<Vec<hir::Statement>> {
        if code.has_handlers {
            return start.unsupported("`try` in bytecode");
        }
        let at = |problem: Problem| problem.at(start);
        let mut instructions = decode(&code.bytes).map_err(at)?;
        let Some(flow) = Flow::new(&mut instructions) else {
            return start.unsupported("loops with several entries in bytecode");
        };
        let count = flow.blocks.len();
        let mut ids = || (0..count).map(|_| self.new_target_id()).collect::<Vec<_>>();
        let (labels, loops) = (ids(), ids());
        let exit = code.is_initializer.then(|| self.new_target_id());
        let is_tolerant = self.classes.is_tolerant(self.class);
        let before = self.state.clone();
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
            is_tolerant,
        };
        let mut body = translator.parameters()?;
        translator.determine_types()?;
        translator.blocks(0, &mut body, 0)?;
        let mut variables: Vec<_> = translator.variables.into_values().collect();
        variables.sort_unstable_by_key(|variable| variable.0);
        let declarations = variables.into_iter();
        let declarations = declarations.map(|variable| hir::Statement::Declare(variable, None));
        body.splice(0..0, declarations);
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
    fn parameters(&mut self) -> Result<Vec<hir::Statement>> {
        let mut body = Vec::new();
        let mut locals = Vec::new();
        let count = if self.code.is_initializer {
            0
        } else {
            self.checker.locals.len()
        };
        for index in 0..count {
            let ty = self.checker.locals[index].ty.erased();
            let value = expression(ty.nir(), hir::ExpressionKind::Local(LocalId(index)));
            let kind = kind_of(on_stack(ty));
            let value = Self::widen(value, ty);
            body.push(self.write(Place::Local(locals.len()), kind, value));
            locals.push(Some(on_stack(ty)));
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
            let result = range
                .clone()
                .try_for_each(|index| self.apply(index, &mut types));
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
                let merged = match &self.types[target] {
                    None => types.clone(),
                    Some(known) => self.merge(known, &types, self.position(last))?,
                };
                if self.types[target].as_ref() != Some(&merged) {
                    self.types[target] = Some(merged);
                    pending.insert((self.flow.blocks[target].order, target));
                }
            }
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
        if !left.is_reference() || !right.is_reference() {
            return None;
        }
        if left.widens_to(right) {
            return Some(right);
        }
        if right.widens_to(left) {
            return Some(left);
        }
        let mut ty = left;
        while let JavaType::Class(class) = ty {
            if right.widens_to(ty) {
                return Some(ty);
            }
            let superclass = self.checker.classes.list[class.index as usize].superclass;
            ty = self.checker.classes.raw_type(superclass?);
        }
        Some(OBJECT)
    }

    /// Changes the types as an instruction does.
    fn apply(&self, index: usize, types: &mut Types) -> Result<()> {
        let position = self.position(index);
        let at = |problem: Problem| problem.at(position);
        let stack = &mut types.stack;
        let pop = |stack: &mut Vec<ValueType>, kind: Kind| match stack.pop() {
            Some(ty) if kind_of(ty) == kind => Ok(ty),
            Some(_) => contradiction(position, "a value has the wrong type"),
            None => contradiction(position, "a value is missing"),
        };
        match &self.instructions[index].operation {
            Operation::Nothing | Operation::Jump(_) | Operation::Unsupported(_) => {}
            Operation::Null => stack.push(JavaType::Null),
            Operation::Int(_) => stack.push(JavaType::Int),
            Operation::Long(_) => stack.push(JavaType::Long),
            Operation::Float(_) => stack.push(JavaType::Float),
            Operation::Double(_) => stack.push(JavaType::Double),
            Operation::Constant(index) => {
                stack.push(match self.code.constants.get(*index).map_err(at)? {
                    Constant::Integer(_) => JavaType::Int,
                    Constant::Long(_) => JavaType::Long,
                    Constant::Float(_) => JavaType::Float,
                    Constant::Double(_) => JavaType::Double,
                    Constant::String(_) => JavaType::String,
                    Constant::Class(_) => {
                        return position.unsupported("`Name.class` in bytecode");
                    }
                    Constant::Other => return position.unsupported("this constant in bytecode"),
                    _ => return contradiction(position, "a constant is of the wrong kind"),
                });
            }
            Operation::Load(kind, local) => match types.locals.get(*local).copied().flatten() {
                Some(ty) if kind_of(ty) == *kind => stack.push(ty),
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
                    && types.locals[before].is_some_and(|ty| kind_of(ty).is_wide())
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
                stack.push(kind.stored());
            }
            Operation::Negate(kind) => {
                pop(stack, *kind)?;
                stack.push(kind.stored());
            }
            Operation::Increment(local, _) => {
                if types.locals.get(*local) != Some(&Some(JavaType::Int)) {
                    return contradiction(position, "a variable has no value of this type");
                }
            }
            Operation::Convert(from, to) => {
                pop(stack, *from)?;
                stack.push(on_stack(*to));
            }
            Operation::Compare(kind, _) => {
                pop(stack, *kind)?;
                pop(stack, *kind)?;
                stack.push(JavaType::Int);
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
                    pop(stack, *kind)?;
                }
            }
            Operation::GetStatic(field) => {
                let member = self.code.constants.member(*field).map_err(at)?;
                stack.push(on_stack(self.field_type(&member, position)?));
            }
            Operation::PutStatic(field) => {
                let member = self.code.constants.member(*field).map_err(at)?;
                let ty = self.field_type(&member, position)?;
                pop(stack, kind_of(on_stack(ty)))?;
            }
            Operation::InvokeStatic(method) | Operation::InvokeVirtual(method) => {
                let member = self.code.constants.member(*method).map_err(at)?;
                let (parameters, result) = self.method_types(&member, position)?;
                for ty in parameters.into_iter().rev() {
                    pop(stack, kind_of(on_stack(ty)))?;
                }
                if matches!(
                    self.instructions[index].operation,
                    Operation::InvokeVirtual(_)
                ) {
                    pop(stack, Kind::Reference)?;
                }
                stack.extend(result.map(on_stack));
            }
        }
        let size = types.stack.iter();
        let size: usize = size.map(|&ty| 1 + usize::from(kind_of(ty).is_wide())).sum();
        if size > self.code.maximum_stack {
            return contradiction(position, "the stack is larger than allowed");
        }
        Ok(())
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
            return Ok(None);
        };
        let range = self.flow.blocks[block].instructions.clone();
        for index in range.clone() {
            let is_jump = is_jump(&self.instructions[index].operation);
            let before = types.clone();
            let mut result = self.apply(index, &mut types);
            if result.is_ok() && !is_jump {
                result = self.instruction(index, &before, body);
            }
            if let Err(error) = result {
                self.fail(&error, body)?;
                return Ok(None);
            }
            if is_jump {
                return self.jump(block, index, &before, body, depth);
            }
        }
        let is_open = self.instructions[range.end - 1].operation.continues();
        if !is_open {
            return Ok(None);
        }
        let next = self.flow.block_at(range.end);
        Ok(self.follow(self.next(block, next), body))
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
                body.push(match (self.exit, kind, self.checker.result) {
                    (Some(exit), ..) => hir::Statement::Break(exit),
                    (None, Some(kind), Some(result)) => {
                        let value = self.read(from_top(0), kind);
                        let from = types.stack[height - 1];
                        let value = self.narrow(value, from, result.erased(), position)?;
                        hir::Statement::Return(Some(as_type(value, result)))
                    }
                    _ => hir::Statement::Return(None),
                });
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
                let value = self.read(from_top(0), kind_of(from));
                body.extend(self.put_static(&member, value, from, position)?);
                return Ok(());
            }
            Operation::InvokeStatic(method) => {
                let member = self.code.constants.member(method).map_err(at)?;
                return self.invoke(&member, true, types, position, body);
            }
            Operation::InvokeVirtual(method) => {
                let member = self.code.constants.member(method).map_err(at)?;
                return self.invoke(&member, false, types, position, body);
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
                let kind = kind_of(types.stack[first + index]);
                let value = self.read(Place::Stack(first + index), kind);
                body.push(self.write(Place::Stack(free + index), kind, value));
            }
        }
        for (to, &from) in moved {
            let kind = kind_of(types.stack[first + from]);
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

    // Members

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

    /// Adds a call. Its arguments are on the stack, above the object if there is one.
    fn invoke(
        &mut self,
        member: &Member,
        is_static: bool,
        types: &Types,
        position: Position,
        body: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let classes = self.checker.classes;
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
            _ => return position.unsupported("calling methods of arrays in bytecode"),
        };
        let candidates = classes.methods(class, &member.name);
        let matches = |&(class, index): &(ClassIndex, usize)| {
            let method = classes.method((class, index));
            let parameters = method.parameters.iter().map(|ty| ty.erased());
            method.is_static == (is_static || is_text)
                && parameters.eq(expected.iter().copied())
                && method.result.is_some() == result.is_some()
        };
        let Some(found) = candidates.into_iter().find(matches) else {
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
        for (index, (&to, declared)) in (first..).zip(
            parameters
                .iter()
                .zip(&method.parameters[expected.len() - parameters.len()..]),
        ) {
            let from = types.stack[index];
            let value = self.read(Place::Stack(index), kind_of(from));
            let value = self.narrow(value, from, to, position)?;
            arguments.push(as_type(value, declared.erased()));
        }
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
            body.push(self.checker.check_null(&object)?);
            if is_text {
                arguments.insert(0, object);
                self.checker.callee(found.0, method, arguments)
            } else if method.is_private() {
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
        const I: ValueType = JavaType::Int;
        const L: ValueType = JavaType::Long;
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
