//! Decides which references functions keep where the garbage collector finds them.
//!
//! LLVM puts values in registers or anywhere on the stack. A reference that is still needed
//! after a call that can collect garbage therefore also goes to a separate stack; see ADR 17.

use neon_nir::{
    BlockId, Constant, Function, FunctionKind, InstructionKind, Module, TerminatorKind, Type,
    ValueId,
};

/// Finds out for each function of a module whether calling it can collect garbage.
pub(crate) fn functions_that_collect(module: &Module) -> Vec<bool> {
    let functions = module.functions();
    let mut callers = vec![Vec::new(); functions.len()];
    let mut collects = vec![false; functions.len()];
    let mut pending = Vec::new();
    for (index, function) in functions.iter().enumerate() {
        collects[index] = match function.kind() {
            FunctionKind::Defined => false,
            FunctionKind::Runtime => neon_abi::runtime::find(&function.name)
                .is_none_or(neon_abi::runtime::RuntimeFunction::may_collect),
            // Nothing is known about it.
            _ => true,
        };
        let instructions = function
            .blocks()
            .iter()
            .flat_map(|block| &block.instructions);
        for instruction in instructions {
            match instruction.kind {
                InstructionKind::NewObject(_) | InstructionKind::NewArray { .. } => {
                    collects[index] = true;
                }
                InstructionKind::Call { callee, .. }
                | InstructionKind::RuntimeCall { callee, .. } => {
                    if let Some(callers) = callers.get_mut(callee.as_u32() as usize) {
                        callers.push(index);
                    }
                }
                _ => {}
            }
        }
        if collects[index] {
            pending.push(index);
        }
    }
    while let Some(function) = pending.pop() {
        for &caller in &callers[function] {
            if !collects[caller] {
                collects[caller] = true;
                pending.push(caller);
            }
        }
    }
    collects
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
}

impl RootPlan {
    pub(crate) fn new(function: &Function, collects: &[bool]) -> Self {
        let mut plan = Self {
            slots: vec![None; function.values().len()],
            slot_count: 0,
        };
        let Some(analysis) = Analysis::new(function, collects) else {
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
        plan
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
    collects: &'a [bool],
    /// The values that are references and not constant.
    references: Vec<usize>,
    /// The position of each value in `references`.
    positions: Vec<Option<usize>>,
    /// What is needed at the start of each block, before its parameters are known.
    at_start: Vec<Needed>,
}

impl<'a> Analysis<'a> {
    /// Returns nothing if the function does not make any calls that matter.
    fn new(function: &'a Function, collects: &'a [bool]) -> Option<Self> {
        let mut is_constant = vec![false; function.values().len()];
        let mut has_calls = false;
        for block in function.blocks() {
            for instruction in &block.instructions {
                has_calls |= can_collect(&instruction.kind, collects);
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
            collects,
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
            let needed = self.walk(block, |_, _| {});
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
    /// `define` with each reference that becomes known and those kept at that point.
    fn walk(&self, block: usize, mut define: impl FnMut(usize, &Set)) -> Needed {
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
        for instruction in block.instructions.iter().rev() {
            if let Some(result) = instruction.result.and_then(|result| self.position(result)) {
                define(result, &needed.after_calls);
                needed.later.remove(result);
                needed.after_calls.remove(result);
            }
            let collects = can_collect(&instruction.kind, self.collects);
            if collects {
                needed.after_calls.add(&needed.later);
            }
            // Defined functions keep their parameters themselves. Those of the runtime use them
            // while the caller does.
            let is_kept = collects && !matches!(instruction.kind, InstructionKind::Call { .. });
            instruction.kind.for_each_operand(|operand| {
                if let Some(position) = self.position(operand) {
                    needed.later.insert(position);
                    if is_kept {
                        needed.after_calls.insert(position);
                    }
                }
            });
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
            self.walk(block, &mut define);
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

fn can_collect(kind: &InstructionKind, collects: &[bool]) -> bool {
    match kind {
        InstructionKind::NewObject(_) | InstructionKind::NewArray { .. } => true,
        InstructionKind::Call { callee, .. } | InstructionKind::RuntimeCall { callee, .. } => {
            let collects = collects.get(callee.as_u32() as usize);
            collects.copied().unwrap_or(true)
        }
        _ => false,
    }
}
