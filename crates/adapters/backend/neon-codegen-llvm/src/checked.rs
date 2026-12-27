//! Finds out where a block is certain to run after another one, so that what was checked there
//! does not have to be checked again.

use neon_nir::{Constant, Function, InstructionKind, IntPredicate, TerminatorKind, ValueId};

/// A step of visiting the blocks of a function.
pub(crate) enum Step {
    /// Visit this block. If there is a reference, it is not null there.
    Enter(usize, Option<ValueId>),
    /// Forget what was learned since the matching `Enter`.
    Leave,
}

/// Visits every block once. What holds at the end of a block that was entered but not left
/// also holds in the current one: every way there leads through that block, directly from one
/// to the next.
pub(crate) fn steps(function: &Function) -> Vec<Step> {
    let blocks = function.blocks();
    let mut defined: Vec<Option<&InstructionKind>> = vec![None; function.values().len()];
    for instruction in blocks.iter().flat_map(|block| &block.instructions) {
        if let Some(result) = instruction.result {
            defined[result.as_u32() as usize] = Some(&instruction.kind);
        }
    }
    let kind_of = |value: ValueId| defined[value.as_u32() as usize];

    // For each block, the jumps that lead there, and from where the last one comes.
    let mut jumps = vec![(0, 0, None); blocks.len()];
    for (index, block) in blocks.iter().enumerate() {
        let Some(terminator) = &block.terminator else {
            continue;
        };
        let checked = match terminator.kind {
            TerminatorKind::Branch { condition, .. } => match kind_of(condition) {
                Some(&InstructionKind::ICmp {
                    predicate,
                    lhs,
                    rhs,
                }) if matches!(
                    kind_of(rhs),
                    Some(InstructionKind::Const(Constant::NullRef(_)))
                ) =>
                {
                    match predicate {
                        IntPredicate::Eq => Some((1, lhs)),
                        IntPredicate::Ne => Some((0, lhs)),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        };
        for (position, target) in terminator.kind.targets().enumerate() {
            let jump = &mut jumps[target.block.as_u32() as usize];
            let value = checked.and_then(|(target, value)| (target == position).then_some(value));
            *jump = (jump.0 + 1, index, value);
        }
    }

    let mut followers = vec![Vec::new(); blocks.len()];
    for (index, &(count, from, _)) in jumps.iter().enumerate().skip(1) {
        if count == 1 {
            followers[from].push(index);
        }
    }
    let mut steps = Vec::with_capacity(blocks.len() * 2);
    let mut is_visited = vec![false; blocks.len()];
    let first = (0..blocks.len()).filter(|&index| index == 0 || jumps[index].0 != 1);
    // Those that remain are never reached: they only lead to each other in a circle.
    for start in first.chain(0..blocks.len()) {
        let mut pending = vec![Some(start)];
        while let Some(next) = pending.pop() {
            let Some(index) = next else {
                steps.push(Step::Leave);
                continue;
            };
            if std::mem::replace(&mut is_visited[index], true) {
                continue;
            }
            // Nothing is known where the search starts.
            let value = jumps[index].2.filter(|_| index != start);
            steps.push(Step::Enter(index, value));
            pending.push(None);
            pending.extend(followers[index].iter().rev().copied().map(Some));
        }
    }
    steps
}
