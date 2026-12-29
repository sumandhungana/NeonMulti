//! Functions that the compiler creates for the lists of a program.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, LocalId};
use neon_nir::{BinaryOp as Nir, Constant, IntPredicate, Type};

use crate::ast::BinaryOp;
use crate::check::{Checker, constant};
use crate::error::Position;
use crate::lists::{add, compare, int, local, make, null, statement, with_statements};
use crate::places::Located;
use crate::selection::{Found, Selection};
use crate::statements::text_arguments;
use crate::types::GoType;
use crate::values::value_of;

/// A function that is created when the program needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Helper {
    /// Prints a list or structure like `fmt.Println`, given the parts of its value. Methods for
    /// text are only used if there is no way through a field with a private name.
    Print(GoType, bool),
    /// Compares two arrays or structures of a type.
    Equal(GoType),
    /// Creates the object of a structure whose fields are zero values.
    Zero(GoType),
    /// Reads what a pointer to a value of a type refers to, except for structures and arrays.
    Load(GoType),
    /// Stores such a value.
    Store(GoType),
    /// Compares such pointers.
    SamePointer(GoType),
    /// Calls a function value of a type.
    Call(GoType),
    /// Copies elements like the runtime's `COPY_ELEMENTS`, but for elements of a type that is an
    /// array itself. They stay the same objects, since slices can refer to them.
    Move(GoType),
    /// A function of the library, by its position there.
    Library(usize),
}

impl Helper {
    /// Whether the code depends on everything else in the program.
    pub(crate) fn is_late(&self) -> bool {
        matches!(
            self,
            Self::Load(_) | Self::Store(_) | Self::SamePointer(_) | Self::Call(_)
        )
    }
}

impl Checker<'_> {
    pub(crate) fn helper_code(&mut self, helper: Helper) -> hir::Function {
        let (name, count, result, body) = match helper {
            Helper::Print(ty, is_visible) => {
                let first = self.locals("list", ty);
                let count = self.frame.locals.len();
                let body = if self.types.fields(ty).is_some() {
                    self.print_structure(ty, first, is_visible)
                } else {
                    self.print_list(ty, first, is_visible)
                };
                ("print", count, None, body)
            }
            Helper::Equal(ty) => {
                let (lhs, rhs) = (self.locals("lhs", ty), self.locals("rhs", ty));
                let count = self.frame.locals.len();
                let body = if self.types.fields(ty).is_some() {
                    self.compare_structures(ty, lhs, rhs)
                } else {
                    self.compare_arrays(ty, lhs, rhs)
                };
                ("equal", count, Some(Type::Bool), body)
            }
            Helper::Zero(ty) => {
                let mut body = Vec::new();
                let parts = self.zero(ty);
                let parts = self.settle(parts, &mut body);
                let object = self.new_object(ty, parts, &mut body);
                let result = object.ty;
                body.push(hir::Statement::Return(Some(object)));
                ("zero", 0, result, body)
            }
            Helper::Load(ty) => {
                let result = self.types.parts(ty)[0];
                ("load", 1, Some(result), self.access_pointer(ty, false))
            }
            Helper::Store(ty) => {
                let count = 1 + self.types.parts_count(ty);
                ("store", count, None, self.access_pointer(ty, true))
            }
            Helper::SamePointer(ty) => ("same", 2, Some(Type::Bool), self.compare_pointers(ty)),
            Helper::Call(ty) => {
                let (count, result, body) = self.dispatch(ty);
                ("call", count, result, body)
            }
            Helper::Move(ty) => ("move", 5, None, self.move_compounds(ty)),
            // These come from source code.
            Helper::Library(_) => ("", 0, None, Vec::new()),
        };
        // Several types can have the same name.
        let number = self.helper(helper).0;
        hir::Function {
            name: format!("<{name} {number}>"),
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

    fn print_list(&mut self, ty: GoType, first: LocalId, is_visible: bool) -> Vec<hir::Statement> {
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
                checker.print_value(element, parts, false, is_visible, output);
            },
            &mut output,
        );
        output.push(print_text(b"]"));
        output
    }

    fn print_structure(
        &mut self,
        ty: GoType,
        first: LocalId,
        is_visible: bool,
    ) -> Vec<hir::Statement> {
        let mut output = vec![print_text(b"{")];
        let fields = self.types.fields(ty).unwrap_or_default().to_vec();
        let mut next = first.0;
        for (index, field) in fields.into_iter().enumerate() {
            if index > 0 {
                output.push(print_text(b" "));
            }
            let parts = self.local_parts(LocalId(next), field.ty);
            next += parts.len();
            // `fmt` cannot call methods of what private fields hold.
            let is_public = field.name.chars().next().is_some_and(char::is_uppercase);
            let is_visible = is_visible && is_public;
            self.print_value(field.ty, parts, false, is_visible, &mut output);
        }
        output.push(print_text(b"}"));
        output
    }

    fn compare_structures(
        &mut self,
        ty: GoType,
        lhs: LocalId,
        rhs: LocalId,
    ) -> Vec<hir::Statement> {
        let mut output = Vec::new();
        let fields = self.types.fields(ty).unwrap_or_default().to_vec();
        let mut before = 0;
        for field in fields {
            let [lhs, rhs] = [lhs, rhs].map(|first| {
                let parts = self.local_parts(LocalId(first.0 + before), field.ty);
                self.operand(field.ty, parts)
            });
            before += self.types.parts_count(field.ty);
            if field.name == "_" {
                continue;
            }
            let differs = self.typed_binary(BinaryOp::NotEqual, field.ty, lhs, rhs);
            output.push(hir::Statement::If {
                condition: value_of(differs),
                then_body: vec![hir::Statement::Return(Some(constant(Constant::Bool(
                    false,
                ))))],
                else_body: Vec::new(),
            });
        }
        output.push(hir::Statement::Return(Some(constant(Constant::Bool(true)))));
        output
    }

    /// Returns parts of a value from a helper, as other functions do.
    pub(crate) fn return_parts(
        &mut self,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        let parts: Vec<_> = parts
            .into_iter()
            .map(|part| self.keep(part, output))
            .collect();
        let mut parts = parts.into_iter();
        let first = parts.next();
        for (index, part) in parts.enumerate() {
            let ty = part.ty;
            let global = self.result_global(index + 1, ty.unwrap_or(Type::I64));
            output.push(hir::Statement::Expression(hir::Expression {
                ty,
                kind: ExpressionKind::AssignGlobal(global, Box::new(part)),
                location: None,
            }));
        }
        output.push(hir::Statement::Return(first));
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

    fn move_compounds(&mut self, ty: GoType) -> Vec<hir::Statement> {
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
                if checker.types.fields(ty).is_some() {
                    let parts = checker.object_parts(&source, ty, output);
                    checker.store_object(&target, ty, parts, output);
                    return;
                }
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

    /// Whether printing a value calls methods of the program.
    pub(crate) fn calls_methods(&self, ty: GoType, is_first: bool) -> bool {
        let mut open = vec![(ty, is_first)];
        let mut seen = std::collections::HashSet::new();
        while let Some((ty, is_first)) = open.pop() {
            if !seen.insert((ty, is_first)) {
                continue;
            }
            if self.print_method(ty).is_some() {
                return true;
            }
            if let Some(target) = self.types.target(ty).filter(|_| is_first) {
                open.push((target, false));
            }
            open.extend(self.types.element(ty).map(|element| (element, false)));
            let fields = self.types.fields(ty).unwrap_or_default();
            open.extend(fields.iter().map(|field| (field.ty, false)));
        }
        false
    }

    /// The method that `fmt` calls to print a value.
    fn print_method(&self, ty: GoType) -> Option<Selection> {
        let error = self.text_method(ty, "Error");
        error.or_else(|| self.text_method(ty, "String"))
    }

    /// Prints a value given by its parts. The first value is one that is not within another one.
    pub(crate) fn print_value(
        &mut self,
        ty: GoType,
        parts: Vec<hir::Expression>,
        is_first: bool,
        is_visible: bool,
        output: &mut Vec<hir::Statement>,
    ) {
        let parts = self.settle(parts, output);
        let target = self.types.target(ty);
        let has_nil = self.types.has_nil(ty) && self.types.element(ty).is_none();
        if let Some(method) = self.print_method(ty).filter(|_| is_visible) {
            let mut body = Vec::new();
            let is_direct = method.path.is_empty();
            let takes_nil = match method.found {
                Found::Method(index) => is_direct && self.needs_pointer(index),
                Found::Field => false,
            };
            let base = Located::Value(self.operand(ty, parts.clone()));
            // What the method itself prints comes before the line.
            body.push(statement(ExpressionKind::RuntimeCall(
                &runtime::PRINT_DIRECT,
                Vec::new(),
            )));
            if let Ok(text) = self.text_of(base, &method, &mut body) {
                body.push(statement(ExpressionKind::RuntimeCall(
                    &runtime::PRINT_COLLECTED,
                    Vec::new(),
                )));
                body.push(statement(ExpressionKind::RuntimeCall(
                    &runtime::PRINT_BYTES,
                    text,
                )));
            }
            if has_nil && !takes_nil {
                self.print_unless_nil(&parts, body, output);
            } else {
                output.append(&mut body);
            }
            return;
        }
        if has_nil {
            let mut body = Vec::new();
            let target = target.filter(|&target| {
                is_first
                    && (self.types.fields(target).is_some() || self.types.element(target).is_some())
                    && self.types.underlying(target) != GoType::String
            });
            let pointer = parts[0].clone();
            if let Some(target) = target {
                body.push(print_text(b"&"));
                let pointer = self.operand(ty, vec![pointer]);
                if let Ok(place) = self.pointee(Position::LIBRARY, pointer, &mut body) {
                    let value = self.load(&place, &mut body);
                    let parts = self.parts_of(value);
                    self.print_value(target, parts, false, is_visible, &mut body);
                }
            } else {
                body.push(statement(ExpressionKind::RuntimeCall(
                    &runtime::GO_PRINT_POINTER,
                    vec![pointer],
                )));
            }
            self.print_unless_nil(&parts, body, output);
            return;
        }
        let call = match self.types.underlying(ty) {
            GoType::Slice(_) | GoType::Array(_) | GoType::Structure(_) => {
                ExpressionKind::Call(self.helper(Helper::Print(ty, is_visible)), parts)
            }
            GoType::String => ExpressionKind::RuntimeCall(&runtime::PRINT_BYTES, parts),
            basic => {
                for part in parts {
                    output.push(crate::statements::print_scalar(basic, part));
                }
                return;
            }
        };
        output.push(statement(call));
    }

    fn print_unless_nil(
        &self,
        parts: &[hir::Expression],
        body: Vec<hir::Statement>,
        output: &mut Vec<hir::Statement>,
    ) {
        let nil = null(parts[0].ty.unwrap_or(Type::Ptr));
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Eq, parts[0].clone(), nil),
            then_body: vec![print_text(b"<nil>")],
            else_body: body,
        });
    }

    /// Returns the array or structure at an index of an array of these, and creates it if nothing
    /// has used it before. The operands must have no effects.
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
        let new = if self.types.fields(ty).is_some() {
            make(
                stored,
                ExpressionKind::Call(self.helper(Helper::Zero(ty)), Vec::new()),
            )
        } else {
            self.zero(ty).swap_remove(0)
        };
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
