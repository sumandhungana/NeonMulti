//! Visits all parts of HIR, and finds out what functions do.

use crate::{Expression, ExpressionKind, FunctionIndex, LocalId, Program, Statement};

/// A part of a function.
pub(crate) enum Node<'a> {
    /// A statement that gives a variable a value.
    Declare(LocalId),
    /// A `throw` statement.
    Throw,
    /// An expression, visited before its operands.
    Expression(&'a Expression),
}

/// Calls `visit` for everything in `statements`, and whether a surrounding `Try` handles
/// what is thrown there.
pub(crate) fn walk(
    statements: &[Statement],
    is_caught: bool,
    visit: &mut dyn FnMut(&Node<'_>, bool),
) {
    for statement in statements {
        match statement {
            Statement::Declare(local, value) => {
                visit(&Node::Declare(*local), is_caught);
                if let Some(value) = value {
                    walk_expression(value, is_caught, visit);
                }
            }
            Statement::Expression(expression) | Statement::Return(Some(expression)) => {
                walk_expression(expression, is_caught, visit);
            }
            Statement::Throw(exception) => {
                visit(&Node::Throw, is_caught);
                walk_expression(exception, is_caught, visit);
            }
            Statement::Block(statements) => walk(statements, is_caught, visit),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                walk_expression(condition, is_caught, visit);
                walk(then_body, is_caught, visit);
                walk(else_body, is_caught, visit);
            }
            Statement::Loop(statement) => {
                if let Some(condition) = &statement.condition {
                    walk_expression(condition, is_caught, visit);
                }
                walk(&statement.body, is_caught, visit);
                walk(&statement.update, is_caught, visit);
            }
            Statement::Switch(statement) => {
                walk_expression(&statement.value, is_caught, visit);
                for case in &statement.cases {
                    walk(&case.body, is_caught, visit);
                }
            }
            Statement::Try(statement) => {
                walk(&statement.body, true, visit);
                visit(&Node::Declare(statement.exception), is_caught);
                walk(&statement.handler, is_caught, visit);
            }
            Statement::Break(_)
            | Statement::Continue(_)
            | Statement::Unreachable
            | Statement::Return(None) => {}
        }
    }
}

/// Like [`walk`], for an expression.
pub(crate) fn walk_expression(
    expression: &Expression,
    is_caught: bool,
    visit: &mut dyn FnMut(&Node<'_>, bool),
) {
    visit(&Node::Expression(expression), is_caught);
    match &expression.kind {
        ExpressionKind::Constant(_)
        | ExpressionKind::NewObject(_)
        | ExpressionKind::TypeIndex(_)
        | ExpressionKind::DataArray(..)
        | ExpressionKind::Data(_)
        | ExpressionKind::Local(_)
        | ExpressionKind::Global(_) => {}
        ExpressionKind::Sequence(statements, value) => {
            walk(statements, is_caught, visit);
            walk_expression(value, is_caught, visit);
        }
        ExpressionKind::CheckedDivide {
            lhs, rhs, on_zero, ..
        } => {
            walk_expression(lhs, is_caught, visit);
            walk_expression(rhs, is_caught, visit);
            walk(on_zero, is_caught, visit);
        }
        ExpressionKind::Binary(_, lhs, rhs)
        | ExpressionKind::CompareInt(_, lhs, rhs)
        | ExpressionKind::CompareFloat(_, lhs, rhs)
        | ExpressionKind::ArrayGet(lhs, rhs)
        | ExpressionKind::SetField(lhs, _, rhs)
        | ExpressionKind::And(lhs, rhs)
        | ExpressionKind::Or(lhs, rhs) => {
            walk_expression(lhs, is_caught, visit);
            walk_expression(rhs, is_caught, visit);
        }
        ExpressionKind::Assign(_, operand)
        | ExpressionKind::Exchange(_, operand)
        | ExpressionKind::AssignGlobal(_, operand)
        | ExpressionKind::ExchangeGlobal(_, operand)
        | ExpressionKind::FloatNegate(operand)
        | ExpressionKind::Convert(_, operand)
        | ExpressionKind::NewArray(_, operand)
        | ExpressionKind::GetField(operand, _)
        | ExpressionKind::TypeOf(operand)
        | ExpressionKind::InstanceOf(_, operand)
        | ExpressionKind::Cast(operand)
        | ExpressionKind::ArrayLength(operand) => walk_expression(operand, is_caught, visit),
        ExpressionKind::Conditional(first, second, third)
        | ExpressionKind::ArraySet(first, second, third) => {
            for operand in [first, second, third] {
                walk_expression(operand, is_caught, visit);
            }
        }
        ExpressionKind::Call(_, arguments) | ExpressionKind::RuntimeCall(_, arguments) => {
            for argument in arguments {
                walk_expression(argument, is_caught, visit);
            }
        }
    }
}

/// What calling each function can do, by its index.
pub(crate) struct Effects {
    /// Whether it can end with an exception.
    pub(crate) throws: Vec<bool>,
    /// Whether it can read the call stack.
    pub(crate) reads_stack: Vec<bool>,
}

impl Effects {
    pub(crate) fn of(program: &Program) -> Self {
        let count = program.functions.len();
        let mut effects = Self {
            throws: vec![false; count],
            reads_stack: vec![false; count],
        };
        // By callee: the functions with calls that pass on its exceptions, and all callers.
        let mut throwing: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut calling: Vec<Vec<usize>> = vec![Vec::new(); count];
        let frames = program.call_stack.map(|stack| stack.frames);
        for (index, function) in program.functions.iter().enumerate() {
            walk(&function.body, false, &mut |node, is_caught| match node {
                Node::Throw => effects.throws[index] |= !is_caught,
                Node::Expression(expression) => match &expression.kind {
                    ExpressionKind::Call(FunctionIndex(callee), _) => {
                        calling[*callee].push(index);
                        if !is_caught {
                            throwing[*callee].push(index);
                        }
                    }
                    ExpressionKind::Global(global) if Some(*global) == frames => {
                        effects.reads_stack[index] = true;
                    }
                    _ => {}
                },
                Node::Declare(_) => {}
            });
        }
        spread(&mut effects.throws, &throwing);
        spread(&mut effects.reads_stack, &calling);
        effects
    }
}

/// Extends a property of functions to their callers, directly or not.
fn spread(property: &mut [bool], callers: &[Vec<usize>]) {
    let mut pending: Vec<usize> = (0..property.len()).filter(|&f| property[f]).collect();
    while let Some(function) = pending.pop() {
        for &caller in &callers[function] {
            if !std::mem::replace(&mut property[caller], true) {
                pending.push(caller);
            }
        }
    }
}
