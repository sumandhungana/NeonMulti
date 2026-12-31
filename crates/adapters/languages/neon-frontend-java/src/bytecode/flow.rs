//! Finds loops and branches in code that jumps freely.
//!
//! This follows "Beyond Relooper" (Ramsey, 2022). A block that only one other leads to is placed
//! where that one ends. A block that several lead to follows a labelled statement around all of
//! them, which they leave with `break`. Jumps back become `continue`.
//!
//! What runs after a loop would end up within it that way. It is placed behind the loop instead,
//! so that code with many loops in a row does not become deeply nested.

use std::ops::Range;

use super::instructions::{Instruction, Operation};

/// Instructions that always run one after the other, and where they are placed.
#[derive(Debug, Default)]
pub(super) struct Block {
    pub(super) instructions: Range<usize>,
    /// The handlers for exceptions here, by their numbers.
    pub(super) handlers: Vec<usize>,
    /// Whether jumps back lead here.
    pub(super) is_loop: bool,
    /// Whether it follows a labelled statement, instead of being part of another block.
    pub(super) is_labelled: bool,
    /// The labelled blocks right after this one, in order. Within the loop, if this begins one.
    pub(super) followers: Vec<usize>,
    /// The blocks after the loop that this one begins, in order.
    pub(super) after_loop: Vec<usize>,
    /// How many blocks can only be reached through this one, including itself.
    pub(super) size: usize,
    /// The position in an order in which jumps back are the only ones to earlier blocks.
    pub(super) order: usize,
}

/// Instructions whose exceptions lead to another one.
#[derive(Debug)]
pub(super) struct Protected {
    pub(super) instructions: Range<usize>,
    pub(super) target: usize,
}

#[derive(Debug)]
pub(super) struct Flow {
    pub(super) blocks: Vec<Block>,
    /// The block that begins with each instruction.
    starts: Vec<Option<usize>>,
    /// The first block of each handler.
    handlers: Vec<usize>,
}

impl Flow {
    /// The block that a jump to an instruction leads to.
    pub(super) fn block_at(&self, instruction: usize) -> usize {
        self.starts[instruction].expect("jumps lead to the start of a block")
    }

    /// The block that a handler begins with.
    pub(super) fn handler_block(&self, handler: usize) -> usize {
        self.handlers[handler]
    }

    /// Whether going from one block to another is a jump back.
    pub(super) fn is_back(&self, from: usize, to: usize) -> bool {
        self.blocks[to].order <= self.blocks[from].order
    }

    /// Analyzes instructions whose jumps are valid. `None` if there is a loop that begins in
    /// several places, which compilers for Java do not create.
    pub(super) fn new(instructions: &mut [Instruction], handlers: &[Protected]) -> Option<Self> {
        let (mut blocks, starts, successors) = split(instructions, handlers);
        let count = blocks.len();
        let reversed = finishing_order(&successors);
        for (order, &block) in reversed.iter().rev().enumerate() {
            blocks[block].order = order;
        }
        let forward: Vec<usize> = reversed.iter().rev().copied().collect();
        let mut predecessors = vec![Vec::new(); count];
        for &block in &forward {
            for &next in &successors[block] {
                predecessors[next].push(block);
            }
        }
        let dominators = dominators(&blocks, &forward, &predecessors);

        let is_back = |from: usize, to: usize| blocks[to].order <= blocks[from].order;
        let mut loops = Loops::new(count);
        let mut is_loop = vec![false; count];
        // Inner loops begin after those around them.
        for &block in forward.iter().rev() {
            let ends = predecessors[block].iter().copied();
            let ends: Vec<_> = ends.filter(|&end| is_back(end, block)).collect();
            if ends.is_empty() {
                continue;
            }
            for &end in &ends {
                let mut dominator = end;
                while blocks[dominator].order > blocks[block].order {
                    dominator = dominators[dominator];
                }
                if dominator != block {
                    return None;
                }
            }
            is_loop[block] = true;
            loops.add(block, ends, &predecessors);
        }

        let mut sizes = vec![1; count];
        for &block in forward.iter().skip(1).rev() {
            sizes[dominators[block]] += sizes[block];
        }
        let mut labelled = vec![false; count];
        let mut followers = vec![Vec::new(); count];
        let mut after_loop = vec![Vec::new(); count];
        for &block in forward.iter().skip(1) {
            let dominator = dominators[block];
            if let Some(left) = loops.outermost_left(dominator, block) {
                labelled[block] = true;
                after_loop[left].push(block);
            } else {
                let mut before = predecessors[block].iter();
                if before
                    .by_ref()
                    .filter(|&&from| !is_back(from, block))
                    .count()
                    > 1
                {
                    labelled[block] = true;
                    followers[dominator].push(block);
                }
            }
        }
        let details = followers.into_iter().zip(after_loop);
        for (index, (followers, after_loop)) in details.enumerate() {
            let block = &mut blocks[index];
            block.is_loop = is_loop[index];
            block.is_labelled = labelled[index];
            block.size = sizes[index];
            block.followers = followers;
            block.after_loop = after_loop;
        }
        let handlers = handlers.iter().filter_map(|handler| starts[handler.target]);
        Some(Self {
            handlers: handlers.collect(),
            blocks,
            starts,
        })
    }
}

/// Splits instructions into blocks. Also returns the block that begins with each instruction, and
/// the blocks that follow each one, without repetitions.
fn split(
    instructions: &mut [Instruction],
    protected: &[Protected],
) -> (Vec<Block>, Vec<Option<usize>>, Vec<Vec<usize>>) {
    let mut is_start = vec![false; instructions.len()];
    is_start[0] = true;
    for (index, instruction) in instructions.iter_mut().enumerate() {
        let operation = &mut instruction.operation;
        for target in operation.targets() {
            is_start[*target] = true;
        }
        let is_end = is_jump(operation) || !operation.continues();
        if is_end && let Some(next) = is_start.get_mut(index + 1) {
            *next = true;
        }
    }
    // All instructions of a block have the same handlers.
    for handler in protected {
        let range = &handler.instructions;
        for index in [range.start, range.end, handler.target] {
            if let Some(is_start) = is_start.get_mut(index) {
                *is_start = true;
            }
        }
    }
    let mut blocks: Vec<Block> = Vec::new();
    let mut starts = vec![None; instructions.len()];
    for (index, _) in is_start
        .iter()
        .enumerate()
        .filter(|(_, is_start)| **is_start)
    {
        if let Some(last) = blocks.last_mut() {
            last.instructions.end = index;
        }
        starts[index] = Some(blocks.len());
        blocks.push(Block {
            instructions: index..instructions.len(),
            ..Block::default()
        });
    }
    for block in &mut blocks {
        let first = block.instructions.start;
        let handlers = protected.iter().enumerate();
        let handlers = handlers.filter(|(_, handler)| handler.instructions.contains(&first));
        block.handlers = handlers.map(|(number, _)| number).collect();
    }
    let successors = blocks.iter().map(|block| {
        let last = &mut instructions[block.instructions.end - 1].operation;
        let mut next = Vec::new();
        for target in last.targets() {
            next.extend(starts[*target]);
        }
        if last.continues() {
            next.extend(starts.get(block.instructions.end).copied().flatten());
        }
        let handlers = block.handlers.iter();
        next.extend(handlers.filter_map(|&handler| starts[protected[handler].target]));
        next.sort_unstable();
        next.dedup();
        next
    });
    let successors = successors.collect();
    (blocks, starts, successors)
}

/// The blocks that can be reached, each after all that follow it except through jumps back.
fn finishing_order(successors: &[Vec<usize>]) -> Vec<usize> {
    let mut order = Vec::new();
    let mut is_known = vec![false; successors.len()];
    is_known[0] = true;
    let mut path = vec![(0, 0)];
    while let Some((block, next)) = path.last_mut() {
        // Later blocks first, which keeps the order of the code where there is a choice.
        let index = successors[*block].len().checked_sub(*next + 1);
        let Some(index) = index else {
            order.push(*block);
            path.pop();
            continue;
        };
        *next += 1;
        let successor = successors[*block][index];
        if !std::mem::replace(&mut is_known[successor], true) {
            path.push((successor, 0));
        }
    }
    order
}

/// The last block that every way to a block leads through, for each except the first (Cooper,
/// Harvey and Kennedy, 2001).
fn dominators(blocks: &[Block], forward: &[usize], predecessors: &[Vec<usize>]) -> Vec<usize> {
    let mut dominators: Vec<Option<usize>> = vec![None; blocks.len()];
    dominators[forward[0]] = Some(forward[0]);
    let mut has_changed = true;
    while has_changed {
        has_changed = false;
        for &block in &forward[1..] {
            let mut common: Option<usize> = None;
            for &before in &predecessors[block] {
                if dominators[before].is_none() {
                    continue;
                }
                let Some(mut left) = common else {
                    common = Some(before);
                    continue;
                };
                let mut right = before;
                while left != right {
                    let later = if blocks[left].order > blocks[right].order {
                        &mut left
                    } else {
                        &mut right
                    };
                    *later = dominators[*later].unwrap_or(forward[0]);
                }
                common = Some(left);
            }
            if dominators[block] != common {
                dominators[block] = common;
                has_changed = true;
            }
        }
    }
    let known = dominators.into_iter();
    known.map(|block| block.unwrap_or(forward[0])).collect()
}

/// Which loops blocks are in. A loop is identified by its first block.
struct Loops {
    innermost: Vec<Option<usize>>,
    /// The loop around each loop.
    around: Vec<Option<usize>>,
}

impl Loops {
    fn new(count: usize) -> Self {
        Self {
            innermost: vec![None; count],
            around: vec![None; count],
        }
    }

    /// The loops that a block is in, starting with the innermost.
    fn of(&self, block: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.innermost[block], |&inner| self.around[inner])
    }

    /// Adds a loop, given the blocks that jump back to its start. Those within it must be known.
    fn add(&mut self, start: usize, ends: Vec<usize>, predecessors: &[Vec<usize>]) {
        self.innermost[start] = Some(start);
        let mut pending = ends;
        while let Some(block) = pending.pop() {
            let outermost = self.of(block).last();
            let first = match outermost {
                Some(known) if known == start => continue,
                Some(inner) => {
                    self.around[inner] = Some(start);
                    inner
                }
                None => {
                    self.innermost[block] = Some(start);
                    block
                }
            };
            pending.extend(&predecessors[first]);
        }
    }

    /// The outermost loop that has one block but not the other.
    fn outermost_left(&self, inside: usize, outside: usize) -> Option<usize> {
        let mut left = None;
        for inner in self.of(inside) {
            if self.of(outside).any(|other| other == inner) {
                break;
            }
            left = Some(inner);
        }
        left
    }
}

/// Whether an operation decides where to continue.
pub(super) const fn is_jump(operation: &Operation) -> bool {
    matches!(
        operation,
        Operation::If(..) | Operation::Jump(_) | Operation::Switch { .. }
    )
}
