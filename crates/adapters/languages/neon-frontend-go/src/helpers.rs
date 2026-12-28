//! Functions that the compiler creates for the lists of a program.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, LocalId};
use neon_nir::{BinaryOp as Nir, Constant, IntPredicate, Type};

use crate::ast::BinaryOp;
use crate::check::{Checker, constant};
use crate::lists::{add, compare, int, local, null, statement, with_statements};
use crate::statements::text_arguments;
use crate::types::GoType;
use crate::values::value_of;

/// A function that is created when the program needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Helper {
    /// Prints a list like `fmt.Println`, given the parts of its value.
    Print(GoType),
    /// Compares two arrays of a type.
    Equal(GoType),
    /// Copies elements like the runtime's `COPY_ELEMENTS`, but for elements of a type that is an
    /// array itself. They stay the same objects, since slices can refer to them.
    Move(GoType),
    /// A function of the library, by its position there.
    Library(usize),
}

impl Checker<'_> {
    pub(crate) fn helper_code(&mut self, helper: Helper) -> hir::Function {
        let (name, count, result, body) = match helper {
            Helper::Print(ty) => {
                let name = format!("<print {}>", self.types.name(ty));
                let first = self.locals("list", ty);
                let count = self.frame.locals.len();
                (name, count, None, self.print_list(ty, first))
            }
            Helper::Equal(ty) => {
                let name = format!("<equal {}>", self.types.name(ty));
                let (lhs, rhs) = (self.locals("lhs", ty), self.locals("rhs", ty));
                let body = self.compare_arrays(ty, lhs, rhs);
                (name, 2, Some(Type::Bool), body)
            }
            Helper::Move(ty) => {
                let name = format!("<move {}>", self.types.name(ty));
                (name, 5, None, self.move_arrays(ty))
            }
            // These come from source code.
            Helper::Library(_) => (String::new(), 0, None, Vec::new()),
        };
        hir::Function {
            name,
            parameter_count: count,
            locals: std::mem::take(&mut self.frame.locals),
            result,
            is_traced: false,
            body,
        }
    }

    /// Counts a new variable from 0 up to a length.
    pub(crate) fn count_up(
        &mut self,
        length: hir::Expression,
        body: impl FnOnce(&mut Self, hir::Expression, &mut Vec<hir::Statement>),
        output: &mut Vec<hir::Statement>,
    ) {
        let index = self.temporary(Type::I64);
        output.push(hir::Statement::Declare(index, Some(int(0))));
        let id = self.new_loop();
        let mut statements = Vec::new();
        body(self, local(index, Type::I64), &mut statements);
        output.push(hir::Statement::Loop(hir::Loop {
            id,
            condition: Some(compare(IntPredicate::Slt, local(index, Type::I64), length)),
            is_condition_last: false,
            body: statements,
            update: vec![assign(index, add(local(index, Type::I64), int(1)))],
        }));
    }

    fn print_list(&mut self, ty: GoType, first: LocalId) -> Vec<hir::Statement> {
        let mut output = vec![print_text(b"[")];
        let element = self.types.element(ty).unwrap_or(GoType::Uint8);
        let mut parts = self.local_parts(first, ty);
        let (start, length) = match self.types.length(ty) {
            Some(length) => (int(0), int(length)),
            None => (parts.swap_remove(1), parts.swap_remove(2)),
        };
        let array = parts.swap_remove(0);
        self.count_up(
            length,
            |checker, index, output| {
                output.push(hir::Statement::If {
                    condition: compare(IntPredicate::Ne, index.clone(), int(0)),
                    then_body: vec![print_text(b" ")],
                    else_body: Vec::new(),
                });
                let parts = checker.element(array, add(start, index), element, output);
                checker.print_parts(element, parts, output);
            },
            &mut output,
        );
        output.push(print_text(b"]"));
        output
    }

    fn compare_arrays(&mut self, ty: GoType, lhs: LocalId, rhs: LocalId) -> Vec<hir::Statement> {
        let mut output = Vec::new();
        let element = self.types.element(ty).unwrap_or(GoType::Uint8);
        let length = self.types.length(ty).unwrap_or(0);
        let arrays = [lhs, rhs].map(|array| self.local_parts(array, ty).swap_remove(0));
        self.count_up(
            int(length),
            |checker, index, output| {
                let [lhs, rhs] = arrays.map(|array| {
                    let parts = checker.element(array, index.clone(), element, output);
                    checker.operand(element, parts)
                });
                let differs = checker.typed_binary(BinaryOp::NotEqual, element, lhs, rhs);
                output.push(hir::Statement::If {
                    condition: value_of(differs),
                    then_body: vec![hir::Statement::Return(Some(constant(Constant::Bool(
                        false,
                    ))))],
                    else_body: Vec::new(),
                });
            },
            &mut output,
        );
        output.push(hir::Statement::Return(Some(constant(Constant::Bool(true)))));
        output
    }

    fn move_arrays(&mut self, ty: GoType) -> Vec<hir::Statement> {
        let array = Type::Ref(self.types.array_of(ty));
        let [target, target_start, source, source_start, count] =
            [array, Type::I64, array, Type::I64, Type::I64].map(|ty| {
                let id = self.temporary(ty);
                local(id, ty)
            });
        let mut output = Vec::new();
        // Within an array, elements that are still needed must not be overwritten.
        let is_backward = hir::Expression {
            ty: Some(Type::Bool),
            kind: ExpressionKind::And(
                Box::new(compare(IntPredicate::Eq, target.clone(), source.clone())),
                Box::new(compare(
                    IntPredicate::Sgt,
                    target_start.clone(),
                    source_start.clone(),
                )),
            ),
            location: None,
        };
        let is_backward = self.keep(is_backward, &mut output);
        let element = self.types.element(ty).unwrap_or(GoType::Uint8);
        let length = self.types.length(ty).unwrap_or(0);
        self.count_up(
            count.clone(),
            |checker, index, output| {
                let last = binary(Nir::Sub, count, int(1));
                let reversed = binary(Nir::Sub, last, index.clone());
                let index = hir::Expression {
                    ty: Some(Type::I64),
                    kind: ExpressionKind::Conditional(
                        Box::new(is_backward),
                        Box::new(reversed),
                        Box::new(index),
                    ),
                    location: None,
                };
                let index = checker.keep(index, output);
                let target_index = checker.keep(add(target_start, index.clone()), output);
                let source_index = checker.keep(add(source_start, index), output);
                let target = checker.inner(target, target_index, ty, output);
                let source = checker.inner(source, source_index, ty, output);
                checker.move_elements(
                    element,
                    (target, int(0)),
                    (source, int(0)),
                    int(length),
                    output,
                );
            },
            &mut output,
        );
        output
    }

    /// Prints a value given by its parts.
    pub(crate) fn print_parts(
        &mut self,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        let call = match ty {
            GoType::Slice(_) | GoType::Array(_) => {
                ExpressionKind::Call(self.helper(Helper::Print(ty)), parts)
            }
            GoType::String => ExpressionKind::RuntimeCall(&runtime::PRINT_BYTES, parts),
            _ => {
                for part in parts {
                    output.push(crate::statements::print_scalar(ty, part));
                }
                return;
            }
        };
        output.push(statement(call));
    }

    /// Returns the array at an index of an array of arrays, and creates it if nothing has used
    /// it before. The operands must have no effects.
    pub(crate) fn inner(
        &mut self,
        array: hir::Expression,
        index: hir::Expression,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let stored = self.types.stored(ty);
        let get = ExpressionKind::ArrayGet(Box::new(array.clone()), Box::new(index.clone()));
        let get = hir::Expression {
            ty: Some(stored),
            kind: get,
            location: None,
        };
        let result = self.temporary(stored);
        output.push(hir::Statement::Declare(result, Some(get)));
        let new = self.zero(ty).swap_remove(0);
        let inner = local(result, stored);
        let set =
            ExpressionKind::ArraySet(Box::new(array), Box::new(index), Box::new(inner.clone()));
        let set = hir::Expression {
            ty: Some(stored),
            kind: set,
            location: None,
        };
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Eq, inner.clone(), null(stored)),
            then_body: vec![assign(result, new), hir::Statement::Expression(set)],
            else_body: Vec::new(),
        });
        inner
    }

    /// Evaluates statements before the first part of a value.
    pub(crate) fn bundle(
        statements: Vec<hir::Statement>,
        mut parts: Vec<hir::Expression>,
    ) -> Vec<hir::Expression> {
        if let Some(first) = parts.first_mut() {
            let value = std::mem::replace(first, int(0));
            *first = with_statements(statements, value);
        }
        parts
    }
}

pub(crate) fn binary(op: Nir, lhs: hir::Expression, rhs: hir::Expression) -> hir::Expression {
    hir::Expression {
        ty: lhs.ty,
        kind: ExpressionKind::Binary(op, Box::new(lhs), Box::new(rhs)),
        location: None,
    }
}

pub(crate) fn assign(local: LocalId, value: hir::Expression) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: value.ty,
        location: value.location,
        kind: ExpressionKind::Assign(local, Box::new(value)),
    })
}

fn print_text(text: &[u8]) -> hir::Statement {
    statement(ExpressionKind::RuntimeCall(
        &runtime::PRINT_TEXT,
        text_arguments(text),
    ))
}
