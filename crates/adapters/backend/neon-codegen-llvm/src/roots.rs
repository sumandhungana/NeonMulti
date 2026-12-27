//! Decides which references functions keep where the garbage collector finds them.
//!
//! LLVM puts values in registers or anywhere on the stack. A reference that is still needed
//! after a call that can collect garbage therefore also goes to a separate stack; see ADR 17.

use std::collections::HashMap;

use neon_nir::{
    BasicBlock, BlockId, Constant, Function, FunctionKind, GlobalId, InstructionKind, IntPredicate,
    Module, TerminatorKind, Type, ValueId,
};

/// When something can collect garbage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Collects {
    Never,
    /// Only if the variable for exceptions is not null afterwards.
    WithException,
    Always,
}

/// What is known about the functions of a module.
pub(crate) struct Collections {
    functions: Vec<Collects>,
    /// A global variable that tells whether there is an exception. Frontends compare it with
    /// null after calls. Creating an exception collects garbage, but most functions do nothing
    /// else that does. Nothing relies on the right choice of the variable, since everything is
    /// proven for the one that was chosen.
    exception: Option<GlobalId>,
}

impl Collections {
    pub(crate) fn new(module: &Module) -> Self {
        let functions = module.functions();
        let mut checks = vec![0_usize; module.globals().len()];
        for function in functions {
            let nulls = Nulls::new(function);
            for block in function.blocks() {
                if let Some(check) = NullCheck::find(block, &nulls) {
                    checks[check.global.as_u32() as usize] += 1;
                }
            }
        }
        let most = (0..checks.len()).max_by_key(|&index| checks[index]);
        let most = most.filter(|&index| checks[index] > 0);
        let exception = most.and_then(|index| u32::try_from(index).ok());

        let mut callers = vec![Vec::new(); functions.len()];
        for (index, function) in functions.iter().enumerate() {
            let instructions = function
                .blocks()
                .iter()
                .flat_map(|block| &block.instructions);
            for instruction in instructions {
                if let InstructionKind::Call { callee, .. } = instruction.kind {
                    callers[callee.as_u32() as usize].push(index);
                }
            }
        }
        let start = |function: &Function| match function.kind() {
            FunctionKind::Defined => Collects::Never,
            FunctionKind::Runtime => {
                let known = neon_abi::runtime::find(&function.name);
                if known.is_none_or(|known| known.may_collect) {
                    Collects::Always
                } else {
                    Collects::Never
                }
            }
            // Nothing is known about it.
            _ => Collects::Always,
        };
        let mut collections = Self {
            functions: functions.iter().map(start).collect(),
            exception: exception.map(GlobalId::from_raw),
        };
        // Repeats for the callers of functions that do more than known before.
        let mut pending: Vec<usize> = (0..functions.len()).collect();
        while let Some(index) = pending.pop() {
            if functions[index].kind() == FunctionKind::Defined {
                let found = collections.examine(&functions[index]);
                if found > collections.functions[index] {
                    collections.functions[index] = found;
                    pending.extend(&callers[index]);
                }
            }
        }
        collections
    }

    fn of(&self, kind: &InstructionKind) -> Collects {
        match kind {
            InstructionKind::NewObject(_) | InstructionKind::NewArray { .. } => Collects::Always,
            InstructionKind::Call { callee, .. } | InstructionKind::RuntimeCall { callee, .. } => {
                let collects = self.functions.get(callee.as_u32() as usize);
                collects.copied().unwrap_or(Collects::Always)
            }
            _ => Collects::Never,
        }
    }

    /// Finds out when a function collects garbage, given what is known about others. Follows
    /// all paths, with what is true at each point if garbage was collected on the way.
    fn examine(&self, function: &Function) -> Collects {
        let instructions = || {
            function
                .blocks()
                .iter()
                .flat_map(|block| &block.instructions)
        };
        if instructions().all(|instruction| self.of(&instruction.kind) == Collects::Never) {
            return Collects::Never;
        }
        let nulls = Nulls::new(function);
        let mut at_start: Vec<Option<Collects>> = vec![None; function.blocks().len()];
        at_start[0] = Some(Collects::Never);
        let mut pending = vec![0];
        let mut result = Collects::Never;
        while let Some(index) = pending.pop() {
            let block = &function.blocks()[index];
            let mut state = at_start[index].unwrap_or(Collects::Never);
            for instruction in &block.instructions {
                state = match instruction.kind {
                    InstructionKind::SetGlobal { global, value }
                        if Some(global) == self.exception =>
                    {
                        match state {
                            Collects::Never => Collects::Never,
                            _ if nulls.is_never_null(value) => Collects::WithException,
                            _ => Collects::Always,
                        }
                    }
                    // This could handle an exception.
                    InstructionKind::Call { .. } if state == Collects::WithException => {
                        Collects::Always
                    }
                    ref kind => state.max(self.of(kind)),
                };
            }
            let Some(terminator) = &block.terminator else {
                continue;
            };
            if matches!(terminator.kind, TerminatorKind::Return(_)) {
                result = result.max(state);
            }
            let check = NullCheck::find(block, &nulls);
            let check = check.filter(|check| {
                Some(check.global) == self.exception && check.is_current(block, check.position)
            });
            for (position, target) in terminator.kind.targets().enumerate() {
                let state = match &check {
                    Some(check) if position == check.if_null => match state {
                        Collects::WithException => Collects::Never,
                        state => state,
                    },
                    Some(_) => state.min(Collects::WithException),
                    None => state,
                };
                let target = target.block.as_u32() as usize;
                if at_start[target].is_none_or(|known| known < state) {
                    at_start[target] = Some(state);
                    pending.push(target);
                }
            }
        }
        result
    }
}

/// Which values of a function are certainly null, or certainly not.
struct Nulls {
    is_null: Vec<bool>,
    is_object: Vec<bool>,
}

impl Nulls {
    fn new(function: &Function) -> Self {
        let mut nulls = Self {
            is_null: vec![false; function.values().len()],
            is_object: vec![false; function.values().len()],
        };
        for instruction in function
            .blocks()
            .iter()
            .flat_map(|block| &block.instructions)
        {
            let Some(result) = instruction.result else {
                continue;
            };
            let result = result.as_u32() as usize;
            match instruction.kind {
                InstructionKind::Const(Constant::NullRef(_)) => nulls.is_null[result] = true,
                InstructionKind::NewObject(_)
                | InstructionKind::NewArray { .. }
                | InstructionKind::DataArray { .. } => nulls.is_object[result] = true,
                InstructionKind::Cast { value, .. } => {
                    nulls.is_object[result] = nulls.is_never_null(value);
                }
                _ => {}
            }
        }
        nulls
    }

    fn is_never_null(&self, value: ValueId) -> bool {
        self.is_object[value.as_u32() as usize]
    }
}

/// The end of a block that reads a global variable and continues in different places if it is
/// null and if it is not.
struct NullCheck {
    global: GlobalId,
    /// The position of the instruction that reads the variable.
    position: usize,
    /// The position of the target for null.
    if_null: usize,
}

impl NullCheck {
    fn find(block: &BasicBlock, nulls: &Nulls) -> Option<Self> {
        let Some(TerminatorKind::Branch { condition, .. }) =
            block.terminator.as_ref().map(|terminator| &terminator.kind)
        else {
            return None;
        };
        let instructions = &block.instructions;
        let find = |value: ValueId| {
            let position = instructions
                .iter()
                .rposition(|instruction| instruction.result == Some(value))?;
            Some((position, &instructions[position].kind))
        };
        let (
            _,
            &InstructionKind::ICmp {
                predicate,
                lhs,
                rhs,
            },
        ) = find(*condition)?
        else {
            return None;
        };
        let if_null = match predicate {
            IntPredicate::Eq => 0,
            IntPredicate::Ne => 1,
            _ => return None,
        };
        let (position, &InstructionKind::GetGlobal(global)) = find(lhs)? else {
            return None;
        };
        nulls.is_null[rhs.as_u32() as usize].then_some(Self {
            global,
            position,
            if_null,
        })
    }

    /// Whether the variable stays the same from an instruction to the end of the block.
    fn is_current(&self, block: &BasicBlock, from: usize) -> bool {
        let mut following = block.instructions[from + 1..].iter();
        !following.any(|instruction| match instruction.kind {
            InstructionKind::Call { .. } => true,
            InstructionKind::SetGlobal { global, .. } => global == self.global,
            _ => false,
        })
    }
}

/// A set of the references of a function.
#[derive(Clone, PartialEq, Eq)]
struct Set(Vec<u64>);

impl Set {
    fn new(count: usize) -> Self {
        Self(vec![0; count.div_ceil(64)])
    }

    fn insert(&mut self, index: usize) {
        self.0[index / 64] |= 1 << (index % 64);
    }

    fn remove(&mut self, index: usize) {
        self.0[index / 64] &= !(1 << (index % 64));
    }

    fn contains(&self, index: usize) -> bool {
        self.0[index / 64] & 1 << (index % 64) != 0
    }

    fn add(&mut self, other: &Self) {
        for (word, other) in self.0.iter_mut().zip(&other.0) {
            *word |= other;
        }
    }

    /// Adds what two other sets have in common.
    fn add_common(&mut self, first: &Self, second: &Self) {
        for (word, (first, second)) in self.0.iter_mut().zip(first.0.iter().zip(&second.0)) {
            *word |= first & second;
        }
    }

    fn iter(&self) -> impl Iterator<Item = usize> {
        self.0.iter().enumerate().flat_map(|(position, &word)| {
            let bits = (0..64).filter(move |bit| word & 1 << bit != 0);
            bits.map(move |bit| position * 64 + bit)
        })
    }
}

/// What is needed at a point of a function.
#[derive(Clone, PartialEq, Eq)]
struct Needed {
    /// The references that are used later.
    later: Set,
    /// Those that are used after a call that can collect garbage and is still to come.
    after_calls: Set,
}

/// Where a function keeps references.
pub(crate) struct RootPlan {
    /// The slot for each value of the function that needs one.
    slots: Vec<Option<usize>>,
    slot_count: usize,
    /// Slots to clear before an instruction, given by its block and position. They can hold
    /// references that are not needed any more, which would keep the objects alive.
    outdated: HashMap<(usize, usize), Vec<usize>>,
}

impl RootPlan {
    pub(crate) fn new(function: &Function, collections: &Collections) -> Self {
        let mut plan = Self {
            slots: vec![None; function.values().len()],
            slot_count: 0,
            outdated: HashMap::new(),
        };
        let Some(analysis) = Analysis::new(function, collections) else {
            return plan;
        };
        // References that are needed at the same time get different slots.
        let conflicts = analysis.conflicts();
        let mut chosen: Vec<Option<usize>> = vec![None; analysis.references.len()];
        for (index, conflicts) in conflicts.iter().enumerate() {
            let Some(conflicts) = conflicts else {
                continue;
            };
            let mut taken = vec![false; plan.slot_count];
            for &other in conflicts {
                if let Some(slot) = chosen[other] {
                    taken[slot] = true;
                }
            }
            let slot = taken.iter().position(|is_taken| !is_taken);
            let slot = slot.unwrap_or(plan.slot_count);
            plan.slot_count = plan.slot_count.max(slot + 1);
            chosen[index] = Some(slot);
            plan.slots[analysis.references[index]] = Some(slot);
        }
        plan.find_outdated(&analysis);
        plan
    }

    /// Follows all paths to find out what the slots can hold at each call.
    fn find_outdated(&mut self, analysis: &Analysis<'_>) {
        if self.slot_count == 0 {
            return;
        }
        let function = analysis.function;
        let slots_of = |set: &Set| {
            let mut slots = Set::new(self.slot_count);
            for reference in set.iter() {
                let slot = self.slots[analysis.references[reference]];
                slot.into_iter().for_each(|slot| slots.insert(slot));
            }
            slots
        };
        // The slots that are needed during each call that can collect garbage.
        let mut calls: Vec<HashMap<usize, Set>> = Vec::new();
        for block in 0..function.blocks().len() {
            let mut needed = HashMap::new();
            analysis.walk(
                block,
                |_, _| {},
                |position, kept| {
                    needed.insert(position, slots_of(kept));
                },
            );
            calls.push(needed);
        }
        let add = |held: &mut Set, values: &[ValueId]| {
            for slot in values.iter().filter_map(|&value| self.slot(value)) {
                held.insert(slot);
            }
        };
        let mut at_start: Vec<Option<Set>> = vec![None; function.blocks().len()];
        let mut start = Set::new(self.slot_count);
        add(&mut start, function.parameters());
        at_start[0] = Some(start);
        let mut outdated = HashMap::new();
        let mut pending = vec![0];
        while let Some(index) = pending.pop() {
            let Some(mut held) = at_start[index].clone() else {
                continue;
            };
            let block = &function.blocks()[index];
            add(&mut held, &block.parameters);
            for (position, instruction) in block.instructions.iter().enumerate() {
                if let Some(needed) = calls[index].get(&position) {
                    let slots: Vec<usize> =
                        held.iter().filter(|&slot| !needed.contains(slot)).collect();
                    for &slot in &slots {
                        held.remove(slot);
                    }
                    outdated.insert((index, position), slots);
                }
                add(&mut held, instruction.result.as_slice());
            }
            let terminator = block.terminator.iter();
            for target in terminator.flat_map(|terminator| terminator.kind.targets()) {
                let target = target.block.as_u32() as usize;
                let mut all = held.clone();
                if let Some(known) = &at_start[target] {
                    all.add(known);
                }
                if at_start[target].as_ref() != Some(&all) {
                    at_start[target] = Some(all);
                    pending.push(target);
                }
            }
        }
        self.outdated = outdated;
    }

    /// The slots to clear before an instruction.
    pub(crate) fn outdated(&self, block: usize, position: usize) -> &[usize] {
        self.outdated
            .get(&(block, position))
            .map_or(&[], Vec::as_slice)
    }

    /// The slot that a value is kept in as soon as it is known.
    pub(crate) fn slot(&self, value: ValueId) -> Option<usize> {
        self.slots.get(value.as_u32() as usize).copied().flatten()
    }

    pub(crate) const fn slot_count(&self) -> usize {
        self.slot_count
    }
}

struct Analysis<'a> {
    function: &'a Function,
    collections: &'a Collections,
    nulls: Nulls,
    /// The values that are references and not constant.
    references: Vec<usize>,
    /// The position of each value in `references`.
    positions: Vec<Option<usize>>,
    /// What is needed at the start of each block, before its parameters are known.
    at_start: Vec<Needed>,
}

impl<'a> Analysis<'a> {
    /// Returns nothing if the function does not make any calls that matter.
    fn new(function: &'a Function, collections: &'a Collections) -> Option<Self> {
        let mut is_constant = vec![false; function.values().len()];
        let mut has_calls = false;
        for block in function.blocks() {
            for instruction in &block.instructions {
                has_calls |= collections.of(&instruction.kind) != Collects::Never;
                if let (
                    InstructionKind::Const(Constant::NullRef(_))
                    | InstructionKind::DataArray { .. },
                    Some(result),
                ) = (&instruction.kind, instruction.result)
                {
                    is_constant[result.as_u32() as usize] = true;
                }
            }
        }
        if !has_calls {
            return None;
        }
        let values = function.values().iter().enumerate();
        let references: Vec<usize> = values
            .filter(|(index, value)| matches!(value.ty, Type::Ref(_)) && !is_constant[*index])
            .map(|(index, _)| index)
            .collect();
        let mut positions = vec![None; function.values().len()];
        for (position, &value) in references.iter().enumerate() {
            positions[value] = Some(position);
        }
        let nothing = Needed {
            later: Set::new(references.len()),
            after_calls: Set::new(references.len()),
        };
        let mut analysis = Self {
            function,
            collections,
            nulls: Nulls::new(function),
            references,
            positions,
            at_start: vec![nothing; function.blocks().len()],
        };
        analysis.solve();
        Some(analysis)
    }

    fn position(&self, value: ValueId) -> Option<usize> {
        self.positions
            .get(value.as_u32() as usize)
            .copied()
            .flatten()
    }

    /// Repeats for the blocks whose successors need more than known before.
    fn solve(&mut self) {
        let count = self.function.blocks().len();
        let mut predecessors = vec![Vec::new(); count];
        for (index, block) in self.function.blocks().iter().enumerate() {
            let terminator = block.terminator.iter();
            for target in terminator.flat_map(|terminator| terminator.kind.targets()) {
                predecessors[target.block.as_u32() as usize].push(index);
            }
        }
        let mut pending: Vec<usize> = (0..count).collect();
        let mut is_pending = vec![true; count];
        while let Some(block) = pending.pop() {
            is_pending[block] = false;
            let needed = self.walk(block, |_, _| {}, |_, _| {});
            if needed != self.at_start[block] {
                self.at_start[block] = needed;
                for &predecessor in &predecessors[block] {
                    if !is_pending[predecessor] {
                        is_pending[predecessor] = true;
                        pending.push(predecessor);
                    }
                }
            }
        }
    }

    /// Goes through a block from its end, and returns what is needed at its start. Calls
    /// `define` with each reference that becomes known and those kept at that point, and `call`
    /// with the position of each instruction that collects garbage and those kept during it.
    fn walk(
        &self,
        block: usize,
        mut define: impl FnMut(usize, &Set),
        mut call: impl FnMut(usize, &Set),
    ) -> Needed {
        let block = &self.function.blocks()[block];
        let mut needed = Needed {
            later: Set::new(self.references.len()),
            after_calls: Set::new(self.references.len()),
        };
        let mut used = Vec::new();
        if let Some(terminator) = &block.terminator {
            for target in terminator.kind.targets() {
                let start = &self.at_start[target.block.as_u32() as usize];
                needed.later.add(&start.later);
                needed.after_calls.add(&start.after_calls);
                used.extend(&target.arguments);
            }
            if let TerminatorKind::Return(Some(value)) = terminator.kind {
                used.push(value);
            }
        }
        for value in used {
            if let Some(position) = self.position(value) {
                needed.later.insert(position);
            }
        }
        for (position, instruction) in block.instructions.iter().enumerate().rev() {
            if let Some(result) = instruction.result.and_then(|result| self.position(result)) {
                define(result, &needed.after_calls);
                needed.later.remove(result);
                needed.after_calls.remove(result);
            }
            let collects = self.collections.of(&instruction.kind);
            if collects == Collects::WithException
                && let Some(with_exception) = self.needed_with_exception(block, position)
            {
                needed
                    .after_calls
                    .add_common(&with_exception, &needed.later);
            } else if collects != Collects::Never {
                needed.after_calls.add(&needed.later);
            }
            // Defined functions keep their parameters themselves. Those of the runtime use them
            // while the caller does.
            let is_kept = collects == Collects::Always
                && !matches!(instruction.kind, InstructionKind::Call { .. });
            instruction.kind.for_each_operand(|operand| {
                if let Some(reference) = self.position(operand) {
                    needed.later.insert(reference);
                    if is_kept {
                        needed.after_calls.insert(reference);
                    }
                }
            });
            if collects == Collects::Always {
                call(position, &needed.after_calls);
            }
        }
        // The parameters become known at the same time.
        let parameters = block.parameters.iter();
        let parameters: Vec<usize> = parameters
            .filter_map(|&parameter| self.position(parameter))
            .collect();
        for &parameter in &parameters {
            define(parameter, &needed.after_calls);
        }
        for parameter in parameters {
            needed.later.remove(parameter);
            needed.after_calls.remove(parameter);
        }
        needed
    }

    /// What is needed after a call if there is an exception, provided that the block looks for
    /// one. This can include references that are not known yet.
    fn needed_with_exception(&self, block: &BasicBlock, call: usize) -> Option<Set> {
        let check = NullCheck::find(block, &self.nulls)?;
        let is_suitable = Some(check.global) == self.collections.exception
            && check.position > call
            && check.is_current(block, call);
        if !is_suitable {
            return None;
        }
        let mut targets = block.terminator.as_ref()?.kind.targets();
        let target = targets.nth(1 - check.if_null)?;
        let mut needed = self.at_start[target.block.as_u32() as usize].later.clone();
        let mut add = |value| {
            if let Some(position) = self.position(value) {
                needed.insert(position);
            }
        };
        target.arguments.iter().copied().for_each(&mut add);
        for instruction in &block.instructions[call + 1..] {
            instruction.kind.for_each_operand(&mut add);
        }
        Some(needed)
    }

    /// For each reference that has to be kept, lists the others that do at the same time.
    fn conflicts(&self) -> Vec<Option<Vec<usize>>> {
        let mut conflicts: Vec<Option<Vec<usize>>> = vec![None; self.references.len()];
        let mut define = |defined: usize, kept: &Set| {
            if !kept.contains(defined) {
                return;
            }
            conflicts[defined].get_or_insert_default();
            for other in kept.iter().filter(|&other| other != defined) {
                conflicts[defined].get_or_insert_default().push(other);
                conflicts[other].get_or_insert_default().push(defined);
            }
        };
        for block in 0..self.function.blocks().len() {
            self.walk(block, &mut define, |_, _| {});
        }
        // The parameters of the function are known from the start.
        if let Some(entry) = self.function.block(BlockId::from_raw(0)) {
            debug_assert!(entry.parameters.is_empty());
            for &parameter in self.function.parameters() {
                if let Some(position) = self.position(parameter) {
                    define(position, &self.at_start[0].after_calls);
                }
            }
        }
        conflicts
    }
}
