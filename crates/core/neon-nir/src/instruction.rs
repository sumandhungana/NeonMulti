//! Instructions and control-flow terminators.

use crate::{
    BlockId, DataId, FieldIndex, FunctionId, GlobalId, HeapTypeId, SourceLocation, Type, ValueId,
};

/// A compile-time constant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Constant {
    /// A truth value.
    Bool(bool),
    /// An 8-bit integer.
    I8(i8),
    /// A 16-bit integer.
    I16(i16),
    /// A 32-bit integer.
    I32(i32),
    /// A 64-bit integer.
    I64(i64),
    /// A binary32 number.
    F32(f32),
    /// A binary64 number.
    F64(f64),
    /// The null native address.
    NullPtr,
    /// The null reference of a heap type.
    NullRef(HeapTypeId),
}

impl Constant {
    /// Returns the type of the constant.
    #[must_use]
    pub const fn ty(self) -> Type {
        match self {
            Self::Bool(_) => Type::Bool,
            Self::I8(_) => Type::I8,
            Self::I16(_) => Type::I16,
            Self::I32(_) => Type::I32,
            Self::I64(_) => Type::I64,
            Self::F32(_) => Type::F32,
            Self::F64(_) => Type::F64,
            Self::NullPtr => Type::Ptr,
            Self::NullRef(heap_type) => Type::Ref(heap_type),
        }
    }
}

/// A binary arithmetic or bitwise operation.
///
/// Both operands and the result have the same type. Integer operations wrap on
/// overflow. Every operation has defined behavior for all inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    /// Integer addition.
    Add,
    /// Integer subtraction.
    Sub,
    /// Integer multiplication.
    Mul,
    /// Signed division, rounding toward zero. Traps on a zero divisor;
    /// `MIN / -1` wraps to `MIN`.
    SDiv,
    /// Unsigned division. Traps on a zero divisor.
    UDiv,
    /// Signed remainder with the sign of the dividend. Traps on a zero divisor;
    /// `MIN % -1` is zero.
    SRem,
    /// Unsigned remainder. Traps on a zero divisor.
    URem,
    /// Bitwise and, also defined on `bool`.
    And,
    /// Bitwise or, also defined on `bool`.
    Or,
    /// Bitwise exclusive or, also defined on `bool`.
    Xor,
    /// Left shift. The amount is taken modulo the bit width.
    Shl,
    /// Sign-extending right shift. The amount is taken modulo the bit width.
    AShr,
    /// Zero-extending right shift. The amount is taken modulo the bit width.
    LShr,
    /// IEEE 754 addition.
    FAdd,
    /// IEEE 754 subtraction.
    FSub,
    /// IEEE 754 multiplication.
    FMul,
    /// IEEE 754 division.
    FDiv,
    /// Floating-point remainder of a division truncated toward zero, like C's
    /// `fmod`.
    FRem,
}

impl BinaryOp {
    /// Returns whether the operation can be applied to operands of type `ty`.
    #[must_use]
    pub const fn accepts(self, ty: Type) -> bool {
        match self {
            Self::FAdd | Self::FSub | Self::FMul | Self::FDiv | Self::FRem => ty.is_float(),
            Self::And | Self::Or | Self::Xor => ty.is_integer() || matches!(ty, Type::Bool),
            Self::Add
            | Self::Sub
            | Self::Mul
            | Self::SDiv
            | Self::UDiv
            | Self::SRem
            | Self::URem
            | Self::Shl
            | Self::AShr
            | Self::LShr => ty.is_integer(),
        }
    }
}

/// A conversion between numeric types, defined for every input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConvertOp {
    /// Widens an integer, repeating its sign bit.
    SExt,
    /// Widens an integer or `bool`, filling with zeros.
    ZExt,
    /// Narrows an integer, discarding high bits.
    Trunc,
    /// Converts a signed integer to the nearest floating-point number, ties to
    /// even.
    SiToFp,
    /// Converts an unsigned integer to the nearest floating-point number, ties to
    /// even.
    UiToFp,
    /// Converts a floating-point number to a signed integer, rounding toward
    /// zero. Values out of range become the nearest representable integer, and
    /// NaN becomes zero.
    FpToSi,
    /// Converts a floating-point number to an unsigned integer like
    /// [`FpToSi`](Self::FpToSi). Negative numbers become zero.
    FpToUi,
    /// Widens `f32` to `f64`.
    FpExt,
    /// Narrows `f64` to the nearest `f32`, ties to even.
    FpTrunc,
}

impl ConvertOp {
    /// Returns whether the operation converts `from` to `to`.
    #[must_use]
    pub fn accepts(self, from: Type, to: Type) -> bool {
        let widens = from.integer_bits() < to.integer_bits();
        let integers = from.is_integer() && to.is_integer();
        match self {
            Self::SExt => integers && widens,
            Self::ZExt => (integers && widens) || (from == Type::Bool && to.is_integer()),
            Self::Trunc => integers && from.integer_bits() > to.integer_bits(),
            Self::SiToFp | Self::UiToFp => from.is_integer() && to.is_float(),
            Self::FpToSi | Self::FpToUi => from.is_float() && to.is_integer(),
            Self::FpExt => from == Type::F32 && to == Type::F64,
            Self::FpTrunc => from == Type::F64 && to == Type::F32,
        }
    }
}

/// A comparison of integers, or an identity test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntPredicate {
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Signed less than.
    Slt,
    /// Signed less than or equal.
    Sle,
    /// Signed greater than.
    Sgt,
    /// Signed greater than or equal.
    Sge,
    /// Unsigned less than.
    Ult,
    /// Unsigned less than or equal.
    Ule,
    /// Unsigned greater than.
    Ugt,
    /// Unsigned greater than or equal.
    Uge,
}

impl IntPredicate {
    /// Returns whether the predicate can compare operands of type `ty`.
    ///
    /// Equality also applies to `bool`, native addresses and managed references,
    /// where it tests identity.
    #[must_use]
    pub const fn accepts(self, ty: Type) -> bool {
        match self {
            Self::Eq | Self::Ne => !ty.is_float(),
            _ => ty.is_integer(),
        }
    }
}

/// An IEEE 754 comparison.
///
/// If either operand is NaN, [`FloatPredicate::Ne`] is true and every other
/// predicate is false.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatPredicate {
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Less than.
    Lt,
    /// Less than or equal.
    Le,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Ge,
}

/// An operation within a basic block. Control flow is expressed separately, by
/// [`TerminatorKind`].
///
/// Object and array operations trap on a null reference, and array accesses
/// trap on an index out of bounds. A frontend whose language raises a catchable
/// error instead must emit an explicit check first.
#[derive(Debug, Clone, PartialEq)]
pub enum InstructionKind {
    /// Produces a constant.
    Const(Constant),
    /// Applies an arithmetic or bitwise operation.
    Binary {
        /// The operation.
        op: BinaryOp,
        /// The left operand.
        lhs: ValueId,
        /// The right operand.
        rhs: ValueId,
    },
    /// Converts a number to another type.
    Convert {
        /// The conversion.
        op: ConvertOp,
        /// The type to convert to.
        ty: Type,
        /// The number to convert.
        operand: ValueId,
    },
    /// Produces the address of constant data, which must not be written to.
    DataAddress(DataId),
    /// Reads a global variable.
    GetGlobal(GlobalId),
    /// Writes a global variable.
    SetGlobal {
        /// The variable to write.
        global: GlobalId,
        /// The value to write.
        value: ValueId,
    },
    /// Flips the sign of a floating-point value, including zero and NaN.
    FNeg(ValueId),
    /// Compares two non-float values, producing `bool`.
    ICmp {
        /// The comparison.
        predicate: IntPredicate,
        /// The left operand.
        lhs: ValueId,
        /// The right operand.
        rhs: ValueId,
    },
    /// Compares two floating-point values, producing `bool`.
    FCmp {
        /// The comparison.
        predicate: FloatPredicate,
        /// The left operand.
        lhs: ValueId,
        /// The right operand.
        rhs: ValueId,
    },
    /// Calls a defined or external function.
    Call {
        /// The function to call.
        callee: FunctionId,
        /// The arguments.
        arguments: Vec<ValueId>,
    },
    /// Calls a NeonMulti runtime service.
    RuntimeCall {
        /// The runtime function to call.
        callee: FunctionId,
        /// The arguments.
        arguments: Vec<ValueId>,
    },
    /// Reserves uninitialized stack memory for one unmanaged value until the
    /// function returns, producing its address.
    StackAlloc(Type),
    /// Reads an unmanaged value from native memory.
    Load {
        /// The type to read.
        ty: Type,
        /// The address to read from.
        address: ValueId,
    },
    /// Writes an unmanaged value to native memory.
    Store {
        /// The address to write to.
        address: ValueId,
        /// The value to write.
        value: ValueId,
    },
    /// Allocates a zero-initialized managed object.
    NewObject(HeapTypeId),
    /// Reads a field of a managed object.
    GetField {
        /// The object.
        object: ValueId,
        /// The field to read.
        field: FieldIndex,
    },
    /// Writes a field of a managed object.
    SetField {
        /// The object.
        object: ValueId,
        /// The field to write.
        field: FieldIndex,
        /// The value to write.
        value: ValueId,
    },
    /// Produces the index of an object's type, an `i32` that is unique within the
    /// module. Traps on a null reference.
    TypeOf(ValueId),
    /// Produces the index of a heap type, as `TypeOf` does for its objects.
    TypeIndex(HeapTypeId),
    /// Tests whether a reference is not null and its object is of a heap type or one
    /// of its subtypes.
    InstanceOf {
        /// The type to test for.
        heap_type: HeapTypeId,
        /// The reference.
        value: ValueId,
    },
    /// Changes the type of a reference. Traps unless it is null or its object is of
    /// the new type or one of its subtypes.
    Cast {
        /// The new type.
        heap_type: HeapTypeId,
        /// The reference.
        value: ValueId,
    },
    /// Allocates a zero-initialized managed array. Traps on a negative length.
    NewArray {
        /// The array type.
        heap_type: HeapTypeId,
        /// The number of elements, of type `i64`.
        length: ValueId,
    },
    /// Produces a reference to a constant array, which must not be written to.
    ///
    /// The elements are given by constant data, with the low byte of each first.
    /// Their type must be a number. The same type and data always give the same
    /// reference.
    DataArray {
        /// The array type.
        heap_type: HeapTypeId,
        /// The elements.
        data: DataId,
    },
    /// Returns the number of elements in a managed array, as `i64`.
    ArrayLength(ValueId),
    /// Reads an element of a managed array.
    ArrayGet {
        /// The array.
        array: ValueId,
        /// The element position, of type `i64`.
        index: ValueId,
    },
    /// Writes an element of a managed array.
    ArraySet {
        /// The array.
        array: ValueId,
        /// The element position, of type `i64`.
        index: ValueId,
        /// The value to write.
        value: ValueId,
    },
    /// A point at which the garbage collector may stop this thread.
    Safepoint,
}

/// An operation with its result and origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Instruction {
    /// The value defined by the instruction, if it produces one.
    pub result: Option<ValueId>,
    /// The operation.
    pub kind: InstructionKind,
    /// The source code the instruction came from.
    pub location: Option<SourceLocation>,
}

impl InstructionKind {
    /// Calls a function with each value that the instruction uses, in order.
    pub fn for_each_operand(&self, mut visit: impl FnMut(ValueId)) {
        match *self {
            Self::Const(_)
            | Self::DataAddress(_)
            | Self::GetGlobal(_)
            | Self::StackAlloc(_)
            | Self::NewObject(_)
            | Self::TypeIndex(_)
            | Self::DataArray { .. }
            | Self::Safepoint => {}
            Self::Convert { operand: value, .. }
            | Self::SetGlobal { value, .. }
            | Self::FNeg(value)
            | Self::Load { address: value, .. }
            | Self::GetField { object: value, .. }
            | Self::TypeOf(value)
            | Self::InstanceOf { value, .. }
            | Self::Cast { value, .. }
            | Self::NewArray { length: value, .. }
            | Self::ArrayLength(value) => visit(value),
            Self::Binary {
                lhs: first,
                rhs: second,
                ..
            }
            | Self::ICmp {
                lhs: first,
                rhs: second,
                ..
            }
            | Self::FCmp {
                lhs: first,
                rhs: second,
                ..
            }
            | Self::Store {
                address: first,
                value: second,
            }
            | Self::SetField {
                object: first,
                value: second,
                ..
            }
            | Self::ArrayGet {
                array: first,
                index: second,
            } => {
                visit(first);
                visit(second);
            }
            Self::ArraySet {
                array,
                index,
                value,
            } => {
                visit(array);
                visit(index);
                visit(value);
            }
            Self::Call { ref arguments, .. } | Self::RuntimeCall { ref arguments, .. } => {
                arguments.iter().copied().for_each(visit);
            }
        }
    }
}

/// A destination block with the arguments for its parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpTarget {
    /// The block to continue in.
    pub block: BlockId,
    /// One argument for each parameter of the block.
    pub arguments: Vec<ValueId>,
}

impl JumpTarget {
    /// Creates a jump target.
    pub fn new(block: BlockId, arguments: impl IntoIterator<Item = ValueId>) -> Self {
        Self {
            block,
            arguments: arguments.into_iter().collect(),
        }
    }
}

/// How control leaves a basic block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminatorKind {
    /// Returns from the function.
    Return(Option<ValueId>),
    /// Continues in another block.
    Jump(JumpTarget),
    /// Chooses between two blocks.
    Branch {
        /// The `bool` that decides.
        condition: ValueId,
        /// Where to continue if the condition is true.
        then_target: JumpTarget,
        /// Where to continue if the condition is false.
        else_target: JumpTarget,
    },
    /// Marks a point that is never executed, such as after a call that does not
    /// return. Reaching it is a compiler bug.
    Unreachable,
}

impl TerminatorKind {
    /// Returns the possible destinations.
    pub fn targets(&self) -> impl Iterator<Item = &JumpTarget> {
        let (first, second) = match self {
            Self::Return(_) | Self::Unreachable => (None, None),
            Self::Jump(target) => (Some(target), None),
            Self::Branch {
                then_target,
                else_target,
                ..
            } => (Some(then_target), Some(else_target)),
        };
        first.into_iter().chain(second)
    }
}

/// A terminator with its origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminator {
    /// How control leaves the block.
    pub kind: TerminatorKind,
    /// The source code the terminator came from.
    pub location: Option<SourceLocation>,
}

impl From<TerminatorKind> for Terminator {
    fn from(kind: TerminatorKind) -> Self {
        Self {
            kind,
            location: None,
        }
    }
}
