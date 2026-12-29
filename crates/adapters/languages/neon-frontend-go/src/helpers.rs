//! Functions that the compiler creates for the lists of a program.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, LocalId};
use neon_nir::{BinaryOp as Nir, Constant, IntPredicate, Type};

use crate::ast::BinaryOp;
use crate::check::{Checker, Result, constant};
use crate::lists::{add, compare, int, local, make, null, statement, with_statements};
use crate::types::{GoType, Signature};
use crate::values::value_of;

/// A function that is created when the program needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Helper {
    /// Writes a value of a type for `fmt`. Methods for text are only used if there is no way to it
    /// through a field with a private name.
    Format(GoType, bool),
    /// The same for what an interface holds.
    FormatAny(bool),
    /// Calls a method of interfaces, by its position in [`Checker::dynamic_methods`].
    Method(usize),
    /// Whether a value has all methods of an interface.
    Implements(GoType),
    /// The name of the first method that a value lacks.
    Missing(GoType),
    /// Compares two interfaces.
    SameInterface,
    /// Computes the hash of a value of a type, and whether that is for a map without entries.
    Hash(GoType, bool),
    /// The same for what an interface holds.
    HashAny(bool),
    /// The same for a pointer to a value that is neither a structure nor an array.
    HashPointer(GoType),
    /// Decides which of two values of a type `fmt` writes first in a map.
    Order(GoType),
    /// The same for what interfaces hold.
    OrderAny,
    /// What the library declares without a body.
    Intrinsic(Intrinsic),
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

/// Functions of the library that the compiler creates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Intrinsic {
    ThrowRecord,
    CallDeferred,
    IsSameValue,
    FailWith,
    TypeName,
    IsText,
    FormatAny,
    FormatPanic,
    FormatNumber,
    IsPrintable,
    PrintText,
    HashOf,
    OrderOf,
    CheckKey,
    RandomNumber,
    StartGoroutine,
    GoroutineFunction,
    PauseGoroutine,
    Yield,
    Sleep,
    Wait,
    Wake,
    CurrentGoroutine,
}

impl Intrinsic {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "throwRecord" => Self::ThrowRecord,
            "callDeferred" => Self::CallDeferred,
            "isSameValue" => Self::IsSameValue,
            "failWith" => Self::FailWith,
            "typeName" => Self::TypeName,
            "isText" => Self::IsText,
            "formatAny" => Self::FormatAny,
            "formatPanic" => Self::FormatPanic,
            "formatNumber" => Self::FormatNumber,
            "isPrintable" => Self::IsPrintable,
            "printText" => Self::PrintText,
            "hashOf" => Self::HashOf,
            "orderOf" => Self::OrderOf,
            "checkKey" => Self::CheckKey,
            "randomNumber" => Self::RandomNumber,
            "startGoroutine" => Self::StartGoroutine,
            "goroutineFunction" => Self::GoroutineFunction,
            "pauseGoroutine" => Self::PauseGoroutine,
            "runtimeGosched" => Self::Yield,
            "sleepFor" => Self::Sleep,
            "waitGoroutine" => Self::Wait,
            "wakeGoroutine" => Self::Wake,
            "currentGoroutine" => Self::CurrentGoroutine,
            _ => return None,
        })
    }
}

impl Helper {
    /// Whether the code depends on everything else in the program.
    pub(crate) fn is_late(&self) -> bool {
        matches!(
            self,
            Self::Load(_)
                | Self::Store(_)
                | Self::SamePointer(_)
                | Self::Call(_)
                | Self::FormatAny(_)
                | Self::Method(_)
                | Self::Implements(_)
                | Self::Missing(_)
                | Self::SameInterface
                | Self::HashAny(_)
                | Self::HashPointer(_)
                | Self::OrderAny
                | Self::Intrinsic(Intrinsic::TypeName | Intrinsic::IsText | Intrinsic::FormatPanic)
        )
    }
}

impl Checker<'_> {
    pub(crate) fn helper_code(&mut self, helper: Helper) -> Result<hir::Function> {
        let (name, count, result, body) = match helper {
            Helper::Format(ty, is_visible) => {
                let (count, body) = self.format_code(ty, is_visible)?;
                ("format", count, None, body)
            }
            Helper::FormatAny(is_visible) => ("format any", 3, None, self.format_any(is_visible)?),
            Helper::Method(index) => {
                let (count, result, body) = self.dispatch_method(index);
                ("method", count, result, body)
            }
            Helper::Implements(ty) => ("implements", 1, Some(Type::Bool), self.implements(ty)),
            Helper::Missing(ty) => {
                let bytes = self.types.parts(GoType::String)[0];
                ("missing", 1, Some(bytes), self.missing(ty))
            }
            Helper::SameInterface => (
                "same interface",
                2,
                Some(Type::Bool),
                self.compare_interfaces(),
            ),
            Helper::Hash(ty, is_empty) => {
                let (count, body) = self.hash_code(ty, is_empty)?;
                ("hash", count, Some(Type::I64), body)
            }
            Helper::HashAny(is_empty) => ("hash any", 1, Some(Type::I64), self.hash_any(is_empty)?),
            Helper::HashPointer(ty) => ("hash pointer", 1, Some(Type::I64), self.hash_pointer(ty)?),
            Helper::Order(ty) => {
                let (count, body) = self.order_code(ty)?;
                ("order", count, Some(Type::I64), body)
            }
            Helper::OrderAny => ("order any", 2, Some(Type::I64), self.order_any()),
            Helper::Intrinsic(intrinsic) => {
                let (count, result, body) = self.intrinsic_code(intrinsic)?;
                ("library", count, result, body)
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
        Ok(hir::Function {
            name: format!("<{name} {number}>"),
            parameter_count: count,
            locals: std::mem::take(&mut self.frame.locals),
            result,
            is_traced: false,
            is_uninterrupted: true,
            body,
        })
    }

    /// The code of a function that the library declares.
    fn intrinsic_code(
        &mut self,
        intrinsic: Intrinsic,
    ) -> Result<(usize, Option<Type>, Vec<hir::Statement>)> {
        let text = |checker: &mut Self| {
            let types = checker.types.parts(GoType::String);
            let parts = types.into_iter().map(|ty| local(checker.temporary(ty), ty));
            parts.collect::<Vec<_>>()
        };
        let bytes = self.types.parts(GoType::String)[0];
        let any = Type::Ref(self.types.any_object());
        Ok(match intrinsic {
            Intrinsic::ThrowRecord => {
                let record = self.library_type("panicRecord")?;
                let ty = self.types.pointer_type(record);
                let record = local(self.temporary(ty), ty);
                (1, None, self.throw_record(record))
            }
            Intrinsic::CallDeferred => {
                let function = self.types.function(Signature::default());
                let record = self.library_type("panicRecord")?;
                let types = [
                    self.types.parts(function)[0],
                    self.types.pointer_type(record),
                ];
                let [function, record] = types.map(|ty| local(self.temporary(ty), ty));
                (2, Some(types[1]), self.call_deferred(function, record))
            }
            Intrinsic::IsSameValue => {
                let [lhs, rhs] = [0, 1].map(|_| local(self.temporary(any), any));
                let same = compare(IntPredicate::Eq, lhs, rhs);
                (
                    2,
                    Some(Type::Bool),
                    vec![hir::Statement::Return(Some(same))],
                )
            }
            Intrinsic::FailWith | Intrinsic::PrintText => {
                let parts = text(self);
                let function = if intrinsic == Intrinsic::FailWith {
                    &runtime::GO_FAIL
                } else {
                    &runtime::PRINT_BYTES
                };
                let call = statement(ExpressionKind::RuntimeCall(function, parts));
                (3, None, vec![call])
            }
            Intrinsic::TypeName => (1, Some(bytes), self.describe_type(false)),
            Intrinsic::IsText => (1, Some(Type::Bool), self.describe_type(true)),
            Intrinsic::FormatAny => {
                let printer = self.library_type("printer")?;
                let types = [self.types.pointer_type(printer), Type::I64, any];
                let arguments = types.map(|ty| local(self.temporary(ty), ty)).to_vec();
                let format = self.helper(Helper::FormatAny(true));
                let call = statement(ExpressionKind::Call(format, arguments));
                (3, None, vec![call])
            }
            Intrinsic::FormatPanic => (2, None, self.format_panic()?),
            Intrinsic::FormatNumber => (4, Some(bytes), self.format_number()),
            Intrinsic::IsPrintable => (1, Some(Type::Bool), self.is_printable()),
            Intrinsic::RandomNumber => {
                let number = ExpressionKind::RuntimeCall(&runtime::GO_RANDOM, Vec::new());
                let number = make(Type::I64, number);
                (
                    0,
                    Some(Type::I64),
                    vec![hir::Statement::Return(Some(number))],
                )
            }
            Intrinsic::GoroutineFunction => {
                let function = self.types.function(Signature::default());
                let ty = self.types.parts(function)[0];
                let object = ExpressionKind::RuntimeCall(&runtime::GO_FUNCTION, Vec::new());
                let result = hir::Statement::Return(Some(make(ty, object)));
                (0, Some(ty), vec![result])
            }
            Intrinsic::StartGoroutine => {
                let function = self.types.function(Signature::default());
                let ty = self.types.parts(function)[0];
                let function = local(self.temporary(ty), ty);
                let call = ExpressionKind::RuntimeCall(&runtime::GO_START, vec![function]);
                (1, None, vec![statement(call)])
            }
            Intrinsic::Sleep => {
                let time = local(self.temporary(Type::I64), Type::I64);
                let call = ExpressionKind::RuntimeCall(&runtime::GO_SLEEP, vec![time]);
                (1, None, vec![statement(call)])
            }
            Intrinsic::Wake => (1, None, self.wake_goroutine()),
            Intrinsic::CurrentGoroutine => (0, Some(Type::I64), Self::current_goroutine()),
            Intrinsic::PauseGoroutine | Intrinsic::Yield | Intrinsic::Wait => {
                let function = match intrinsic {
                    Intrinsic::PauseGoroutine => &runtime::GO_PAUSE,
                    Intrinsic::Yield => &runtime::GO_YIELD,
                    _ => &runtime::GO_WAIT,
                };
                let call = ExpressionKind::RuntimeCall(function, Vec::new());
                (0, None, vec![statement(call)])
            }
            // These are created for each type.
            Intrinsic::HashOf | Intrinsic::OrderOf | Intrinsic::CheckKey => (0, None, Vec::new()),
        })
    }

    /// Like [`count_up`](Self::count_up), for statements that can fail to be created.
    pub(crate) fn try_count_up(
        &mut self,
        length: hir::Expression,
        body: impl FnOnce(&mut Self, hir::Expression, &mut Vec<hir::Statement>) -> Result<()>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut result = Ok(());
        self.count_up(
            length,
            |checker, index, output| result = body(checker, index, output),
            output,
        );
        result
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
