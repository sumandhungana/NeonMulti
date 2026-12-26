//! Control-flow graph reachability and dominance.

use crate::{BlockId, Function};

/// The dominator tree of the blocks reachable from the entry block.
pub(crate) struct Dominators {
    /// Position in reverse postorder, or `None` if unreachable.
    order: Vec<Option<usize>>,
    /// Immediate dominators, both indexed and expressed as reverse postorder
    /// positions. The entry block is its own.
    immediate: Vec<usize>,
}

impl Dominators {
    /// Computes dominators with the Cooper-Harvey-Kennedy algorithm.
    ///
    /// Tolerates malformed functions: missing terminators have no successors and
    /// edges to unknown blocks are ignored.
    pub(crate) fn compute(function: &Function) -> Self {
        let successors: Vec<Vec<usize>> = function
            .blocks()
            .iter()
            .map(|block| {
                block
                    .terminator
                    .iter()
                    .flat_map(|terminator| terminator.kind.targets())
                    .map(|target| target.block.index())
                    .filter(|&target| target < function.blocks().len())
                    .collect()
            })
            .collect();

        let reverse_postorder = reverse_postorder(&successors);
        let mut order = vec![None; successors.len()];
        for (position, &block) in reverse_postorder.iter().enumerate() {
            order[block] = Some(position);
        }

        let mut predecessors = vec![Vec::new(); reverse_postorder.len()];
        for (position, &block) in reverse_postorder.iter().enumerate() {
            for successor in successors[block].iter().filter_map(|&next| order[next]) {
                predecessors[successor].push(position);
            }
        }

        let mut immediate: Vec<Option<usize>> = vec![None; reverse_postorder.len()];
        if let Some(entry) = immediate.first_mut() {
            *entry = Some(0);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for position in 1..immediate.len() {
                let dominator = predecessors[position]
                    .iter()
                    .copied()
                    .filter(|&predecessor| immediate[predecessor].is_some())
                    .reduce(|left, right| intersect(&immediate, left, right));
                if immediate[position] != dominator {
                    immediate[position] = dominator;
                    changed = true;
                }
            }
        }

        Self {
            order,
            // In reverse postorder every reachable block follows at least one
            // predecessor, so the first sweep assigns every entry.
            immediate: immediate.into_iter().flatten().collect(),
        }
    }

    /// Returns whether a block can be reached from the entry block.
    pub(crate) fn is_reachable(&self, block: BlockId) -> bool {
        self.order[block.index()].is_some()
    }

    /// Returns whether every path to `block` passes through `dominator`.
    ///
    /// Vacuously true if `block` is unreachable.
    pub(crate) fn dominates(&self, dominator: BlockId, block: BlockId) -> bool {
        let Some(mut current) = self.order[block.index()] else {
            return true;
        };
        let Some(dominator) = self.order[dominator.index()] else {
            return false;
        };
        // Dominators always come earlier in reverse postorder.
        while current > dominator {
            current = self.immediate[current];
        }
        current == dominator
    }
}

/// Finds the closest common dominator of two blocks.
fn intersect(immediate: &[Option<usize>], mut left: usize, mut right: usize) -> usize {
    while left != right {
        let later = if left > right { &mut left } else { &mut right };
        *later = immediate[*later].expect("dominators of processed blocks are processed");
    }
    left
}

/// Orders reachable blocks so that each precedes its successors, except along
/// back edges. Iterative, so deep graphs cannot overflow the stack.
fn reverse_postorder(successors: &[Vec<usize>]) -> Vec<usize> {
    let mut postorder = Vec::new();
    if successors.is_empty() {
        return postorder;
    }
    let mut visited = vec![false; successors.len()];
    visited[0] = true;
    let mut stack = vec![(0, 0)];
    while let Some((block, next)) = stack.last_mut() {
        if let Some(&successor) = successors[*block].get(*next) {
            *next += 1;
            if !visited[successor] {
                visited[successor] = true;
                stack.push((successor, 0));
            }
        } else {
            postorder.push(*block);
            stack.pop();
        }
    }
    postorder.reverse();
    postorder
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JumpTarget, Signature, TerminatorKind, Type};

    /// Builds a function whose block `i` jumps to the blocks in `edges[i]`.
    fn graph(edges: &[&[u32]]) -> Function {
        let mut function = Function::new("graph", Signature::new([Type::Bool], None));
        let condition = function.parameters()[0];
        for (index, _) in edges.iter().enumerate() {
            function.add_block(format!("b{index}"));
        }
        for (index, targets) in edges.iter().enumerate() {
            let target = |block| JumpTarget::new(BlockId::from_raw(block), []);
            let kind = match **targets {
                [] => TerminatorKind::Return(None),
                [only] => TerminatorKind::Jump(target(only)),
                [first, second] => TerminatorKind::Branch {
                    condition,
                    then_target: target(first),
                    else_target: target(second),
                },
                _ => panic!("at most two successors"),
            };
            function.set_terminator(BlockId::from_index(index), kind);
        }
        function
    }

    fn dominators_of(function: &Function, block: u32) -> Vec<u32> {
        let dominators = Dominators::compute(function);
        (0..function.blocks().len() as u32)
            .filter(|&other| {
                dominators.dominates(BlockId::from_raw(other), BlockId::from_raw(block))
            })
            .collect()
    }

    #[test]
    fn diamond_arms_do_not_dominate_the_join() {
        let function = graph(&[&[1, 2], &[3], &[3], &[]]);
        assert_eq!(dominators_of(&function, 1), [0, 1]);
        assert_eq!(dominators_of(&function, 3), [0, 3]);
    }

    #[test]
    fn loop_header_dominates_body_and_exit() {
        let function = graph(&[&[1], &[2, 3], &[1], &[]]);
        assert_eq!(dominators_of(&function, 1), [0, 1]);
        assert_eq!(dominators_of(&function, 2), [0, 1, 2]);
        assert_eq!(dominators_of(&function, 3), [0, 1, 3]);
    }

    #[test]
    fn irreducible_loop_is_dominated_only_by_the_entry() {
        let function = graph(&[&[1, 2], &[2], &[1, 3], &[]]);
        assert_eq!(dominators_of(&function, 1), [0, 1]);
        assert_eq!(dominators_of(&function, 2), [0, 2]);
        assert_eq!(dominators_of(&function, 3), [0, 2, 3]);
    }

    #[test]
    fn unreachable_blocks_do_not_affect_reachable_ones() {
        let function = graph(&[&[2], &[2], &[]]);
        let dominators = Dominators::compute(&function);
        assert!(!dominators.is_reachable(BlockId::from_raw(1)));
        assert_eq!(dominators_of(&function, 2), [0, 2]);
    }

    #[test]
    fn long_chains_do_not_overflow_the_stack() {
        let count = 100_000;
        let mut function = Function::new("chain", Signature::new([], None));
        for index in 0..count {
            let block = function.add_block("b");
            let next = JumpTarget::new(BlockId::from_raw(index + 1), []);
            function.set_terminator(block, TerminatorKind::Jump(next));
        }
        let last = BlockId::from_raw(count - 1);
        assert!(Dominators::compute(&function).dominates(BlockId::from_raw(0), last));
    }
}
