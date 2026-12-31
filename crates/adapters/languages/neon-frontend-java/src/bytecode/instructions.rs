//! Decodes the instructions of a method.

use crate::ast::BinaryOp;
use crate::types::{JavaType, OBJECT};

use super::class_file::{Bytes, Problem};

/// The types that values have while code computes with them. Smaller numbers and `boolean` are
/// `Int`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Int,
    Long,
    Float,
    Double,
    Reference,
}

/// How values on the stack are removed, copied or exchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StackOperation {
    Pop,
    Pop2,
    Duplicate,
    DuplicateBelow1,
    DuplicateBelow2,
    Duplicate2,
    Duplicate2Below1,
    Duplicate2Below2,
    Swap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Condition {
    /// Compares an `int` with zero.
    Zero(BinaryOp),
    /// Compares two values.
    Pair(BinaryOp, Kind),
    /// Compares a reference with `null`.
    Null(BinaryOp),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Operation {
    Nothing,
    Null,
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    /// A constant, by its position in the constant pool.
    Constant(u16),
    Load(Kind, usize),
    Store(Kind, usize),
    Stack(StackOperation),
    Binary(BinaryOp, Kind),
    Negate(Kind),
    Increment(usize, i32),
    /// Converts a value. Small types become `int` again afterwards.
    Convert(Kind, JavaType),
    /// Compares two numbers. The last value is the result if one of them is none.
    Compare(Kind, i32),
    /// Jumps if the condition is true. Places to jump to are positions of instructions.
    If(Condition, usize),
    Jump(usize),
    Switch {
        cases: Vec<(i32, usize)>,
        default: usize,
    },
    Return(Option<Kind>),
    GetStatic(u16),
    PutStatic(u16),
    InvokeStatic(u16),
    /// Calls a method of an object, through its class or an interface.
    InvokeVirtual(u16),
    /// Calls a constructor, a method of the superclass, or a private method.
    InvokeSpecial(u16),
    GetField(u16),
    PutField(u16),
    New(u16),
    /// Creates an array of numbers or `boolean`.
    NewArray(JavaType),
    NewReferenceArray(u16),
    /// Creates an array of arrays, given how many of its dimensions have a length.
    NewArrays(u16, usize),
    Length,
    /// Reads an element. `byte` stands for `boolean` as well, and `Object` for all references.
    LoadElement(JavaType),
    StoreElement(JavaType),
    Cast(u16),
    InstanceOf(u16),
    /// Takes a lock, or gives it back.
    Lock(bool),
    Throw,
    /// Ends the program, since there is no support for what this does.
    Unsupported(&'static str),
}

impl Operation {
    /// Whether the next instruction can run after this one.
    pub(super) const fn continues(&self) -> bool {
        !matches!(
            self,
            Self::Jump(_)
                | Self::Switch { .. }
                | Self::Return(_)
                | Self::Throw
                | Self::Unsupported(_)
        )
    }

    /// The positions in the list of instructions that this one can jump to.
    pub(super) fn targets(&mut self) -> Vec<&mut usize> {
        match self {
            Self::If(_, target) | Self::Jump(target) => vec![target],
            Self::Switch { cases, default } => {
                let cases = cases.iter_mut().map(|(_, target)| target);
                cases.chain([default]).collect()
            }
            _ => Vec::new(),
        }
    }
}

#[derive(Debug)]
pub(super) struct Instruction {
    /// Where it begins in the code.
    pub(super) offset: usize,
    pub(super) operation: Operation,
}

/// The kinds of values in the order in which families of instructions have them.
const KINDS: [Kind; 5] = [
    Kind::Int,
    Kind::Long,
    Kind::Float,
    Kind::Double,
    Kind::Reference,
];

/// The types of elements in the order in which instructions have them.
const ELEMENTS: [JavaType; 8] = [
    JavaType::Int,
    JavaType::Long,
    JavaType::Float,
    JavaType::Double,
    OBJECT,
    JavaType::Byte,
    JavaType::Char,
    JavaType::Short,
];

/// Decodes all instructions. Jumps then lead to positions in the result.
pub(super) fn decode(code: &[u8]) -> Result<Vec<Instruction>, Problem> {
    let mut bytes = Bytes::new(code);
    let mut instructions = Vec::new();
    // The number of the instruction that begins at each byte.
    let mut starts = vec![None; code.len()];
    while !bytes.is_at_end() {
        let offset = bytes.offset;
        starts[offset] = Some(instructions.len());
        let operation = operation(&mut bytes, offset)?;
        instructions.push(Instruction { offset, operation });
    }
    for instruction in &mut instructions {
        for target in instruction.operation.targets() {
            *target = starts
                .get(*target)
                .copied()
                .flatten()
                .ok_or(Problem::Damaged("a jump leads to no instruction"))?;
        }
    }
    let is_open = |last: &Instruction| last.operation.continues();
    if instructions.last().is_none_or(is_open) {
        return Err(Problem::Damaged("the code of a method has no end"));
    }
    Ok(instructions)
}

fn jump(offset: usize, distance: i32) -> usize {
    let distance = isize::try_from(distance).unwrap_or(isize::MAX);
    // No instruction is that far away, so an invalid place is found later.
    offset.checked_add_signed(distance).unwrap_or(usize::MAX)
}

fn operation(bytes: &mut Bytes<'_>, offset: usize) -> Result<Operation, Problem> {
    use Operation as Op;

    let kind = |index: u8| KINDS[usize::from(index)];
    let code = bytes.u8()?;
    let signed = |bytes: &mut Bytes<'_>| bytes.u16().map(|value| i32::from(value.cast_signed()));
    let target = |bytes: &mut Bytes<'_>| Ok(jump(offset, signed(bytes)?));
    let comparison = |index: u8| {
        [
            BinaryOp::Equal,
            BinaryOp::NotEqual,
            BinaryOp::Less,
            BinaryOp::GreaterEqual,
            BinaryOp::Greater,
            BinaryOp::LessEqual,
        ][usize::from(index)]
    };
    Ok(match code {
        0x00 => Op::Nothing,
        0x01 => Op::Null,
        0x02..=0x08 => Op::Int(i32::from(code) - 3),
        0x09 | 0x0a => Op::Long(i64::from(code) - 9),
        0x0b..=0x0d => Op::Float(f32::from(code) - 11.0),
        0x0e | 0x0f => Op::Double(f64::from(code) - 14.0),
        0x10 => Op::Int(bytes.u8()?.cast_signed().into()),
        0x11 => Op::Int(bytes.u16()?.cast_signed().into()),
        0x12 => Op::Constant(bytes.u8()?.into()),
        0x13 | 0x14 => Op::Constant(bytes.u16()?),
        0x15..=0x19 => Op::Load(kind(code - 0x15), bytes.u8()?.into()),
        0x1a..=0x2d => Op::Load(kind((code - 0x1a) / 4), usize::from((code - 0x1a) % 4)),
        0x36..=0x3a => Op::Store(kind(code - 0x36), bytes.u8()?.into()),
        0x3b..=0x4e => Op::Store(kind((code - 0x3b) / 4), usize::from((code - 0x3b) % 4)),
        0x57..=0x5f => Op::Stack(
            [
                StackOperation::Pop,
                StackOperation::Pop2,
                StackOperation::Duplicate,
                StackOperation::DuplicateBelow1,
                StackOperation::DuplicateBelow2,
                StackOperation::Duplicate2,
                StackOperation::Duplicate2Below1,
                StackOperation::Duplicate2Below2,
                StackOperation::Swap,
            ][usize::from(code - 0x57)],
        ),
        0x60..=0x73 => {
            let operators = [
                BinaryOp::Add,
                BinaryOp::Subtract,
                BinaryOp::Multiply,
                BinaryOp::Divide,
                BinaryOp::Remainder,
            ];
            let index = code - 0x60;
            Op::Binary(operators[usize::from(index / 4)], kind(index % 4))
        }
        0x74..=0x77 => Op::Negate(kind(code - 0x74)),
        0x78..=0x83 => {
            let operators = [
                BinaryOp::ShiftLeft,
                BinaryOp::ShiftRight,
                BinaryOp::ShiftRightUnsigned,
                BinaryOp::BitAnd,
                BinaryOp::BitOr,
                BinaryOp::BitXor,
            ];
            let index = code - 0x78;
            Op::Binary(operators[usize::from(index / 2)], kind(index % 2))
        }
        0x84 => Op::Increment(bytes.u8()?.into(), bytes.u8()?.cast_signed().into()),
        0x85..=0x90 => {
            let types = [
                JavaType::Int,
                JavaType::Long,
                JavaType::Float,
                JavaType::Double,
            ];
            let index = usize::from(code - 0x85);
            // Three for each type, leaving out the type itself.
            let (from, to) = (index / 3, index % 3);
            Op::Convert(KINDS[from], types[to + usize::from(to >= from)])
        }
        0x91 => Op::Convert(Kind::Int, JavaType::Byte),
        0x92 => Op::Convert(Kind::Int, JavaType::Char),
        0x93 => Op::Convert(Kind::Int, JavaType::Short),
        0x94 => Op::Compare(Kind::Long, 0),
        0x95 => Op::Compare(Kind::Float, -1),
        0x96 => Op::Compare(Kind::Float, 1),
        0x97 => Op::Compare(Kind::Double, -1),
        0x98 => Op::Compare(Kind::Double, 1),
        0x99..=0x9e => Op::If(Condition::Zero(comparison(code - 0x99)), target(bytes)?),
        0x9f..=0xa4 => {
            let condition = Condition::Pair(comparison(code - 0x9f), Kind::Int);
            Op::If(condition, target(bytes)?)
        }
        0xa5 | 0xa6 => {
            let condition = Condition::Pair(comparison(code - 0xa5), Kind::Reference);
            Op::If(condition, target(bytes)?)
        }
        0xa7 => Op::Jump(target(bytes)?),
        0xaa | 0xab => switch(bytes, offset, code == 0xaa)?,
        0xac..=0xb0 => Op::Return(Some(kind(code - 0xac))),
        0xb1 => Op::Return(None),
        0x2e..=0x35 => Op::LoadElement(ELEMENTS[usize::from(code - 0x2e)]),
        0x4f..=0x56 => Op::StoreElement(ELEMENTS[usize::from(code - 0x4f)]),
        0xb2 => Op::GetStatic(bytes.u16()?),
        0xb3 => Op::PutStatic(bytes.u16()?),
        0xb4 => Op::GetField(bytes.u16()?),
        0xb5 => Op::PutField(bytes.u16()?),
        0xb6 => Op::InvokeVirtual(bytes.u16()?),
        0xb7 => Op::InvokeSpecial(bytes.u16()?),
        0xb8 => Op::InvokeStatic(bytes.u16()?),
        0xb9 => {
            let method = bytes.u16()?;
            bytes.take(2)?;
            Op::InvokeVirtual(method)
        }
        0xbb => Op::New(bytes.u16()?),
        0xbc => Op::NewArray(match bytes.u8()? {
            4 => JavaType::Boolean,
            5 => JavaType::Char,
            6 => JavaType::Float,
            7 => JavaType::Double,
            8 => JavaType::Byte,
            9 => JavaType::Short,
            10 => JavaType::Int,
            11 => JavaType::Long,
            _ => return Err(Problem::Damaged("an array has elements of an unknown type")),
        }),
        0xbd => Op::NewReferenceArray(bytes.u16()?),
        0xbe => Op::Length,
        0xbf => Op::Throw,
        0xc0 => Op::Cast(bytes.u16()?),
        0xc1 => Op::InstanceOf(bytes.u16()?),
        0xc2 | 0xc3 => Op::Lock(code == 0xc2),
        0xc5 => match (bytes.u16()?, bytes.u8()?) {
            (_, 0) => return Err(Problem::Damaged("an array has no dimensions")),
            (class, count) => Op::NewArrays(class, count.into()),
        },
        0xc4 => {
            let code = bytes.u8()?;
            let local = usize::from(bytes.u16()?);
            match code {
                0x15..=0x19 => Op::Load(kind(code - 0x15), local),
                0x36..=0x3a => Op::Store(kind(code - 0x36), local),
                0x84 => Op::Increment(local, bytes.u16()?.cast_signed().into()),
                0xa9 => Op::Unsupported("subroutines in bytecode"),
                _ => return Err(UNKNOWN),
            }
        }
        0xc6 | 0xc7 => Op::If(Condition::Null(comparison(code - 0xc6)), target(bytes)?),
        0xc8 => Op::Jump(jump(offset, bytes.i32()?)),
        _ => {
            let (length, feature) = match code {
                0xa8 => (2, "subroutines in bytecode"),
                0xc9 => (4, "subroutines in bytecode"),
                0xa9 => (1, "subroutines in bytecode"),
                0xba => (
                    4,
                    "`invokedynamic` (lambda expressions and joined text) in bytecode",
                ),
                _ => return Err(UNKNOWN),
            };
            bytes.take(length)?;
            Op::Unsupported(feature)
        }
    })
}

const UNKNOWN: Problem = Problem::Damaged("there is an unknown instruction");

fn switch(bytes: &mut Bytes<'_>, offset: usize, is_table: bool) -> Result<Operation, Problem> {
    bytes.take(bytes.offset.wrapping_neg() % 4)?;
    let default = jump(offset, bytes.i32()?);
    let mut cases = Vec::new();
    if is_table {
        let (low, high) = (bytes.i32()?, bytes.i32()?);
        let count = i64::from(high) - i64::from(low) + 1;
        let fits = usize::try_from(count).is_ok_and(|count| count <= bytes.remaining() / 4);
        if low > high || !fits {
            return Err(Problem::Damaged("a `switch` has an invalid size"));
        }
        for label in low..=high {
            cases.push((label, jump(offset, bytes.i32()?)));
        }
    } else {
        for _ in 0..bytes.u32()? {
            let label = bytes.i32()?;
            if cases.last().is_some_and(|&(last, _)| last >= label) {
                return Err(Problem::Damaged("the cases of a `switch` are not in order"));
            }
            cases.push((label, jump(offset, bytes.i32()?)));
        }
    }
    Ok(Operation::Switch { cases, default })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operations(code: &[u8]) -> Vec<Operation> {
        let instructions = decode(code).unwrap();
        instructions.into_iter().map(|i| i.operation).collect()
    }

    #[test]
    fn families_have_the_right_kinds() {
        use Operation as Op;
        let ret = Op::Return(None);
        let cases = [
            (0x1a, Op::Load(Kind::Int, 0)),
            (0x2d, Op::Load(Kind::Reference, 3)),
            (0x4a, Op::Store(Kind::Double, 3)),
            (0x73, Op::Binary(BinaryOp::Remainder, Kind::Double)),
            (0x7d, Op::Binary(BinaryOp::ShiftRightUnsigned, Kind::Long)),
            (0x85, Op::Convert(Kind::Int, JavaType::Long)),
            (0x88, Op::Convert(Kind::Long, JavaType::Int)),
            (0x8b, Op::Convert(Kind::Float, JavaType::Int)),
            (0x8d, Op::Convert(Kind::Float, JavaType::Double)),
            (0x90, Op::Convert(Kind::Double, JavaType::Float)),
        ];
        for (code, expected) in cases {
            assert_eq!(operations(&[code, 0xb1]), [expected, ret.clone()]);
        }
    }

    #[test]
    fn jumps_lead_to_instructions() {
        use Operation as Op;
        // Back to the first instruction.
        let condition = Condition::Zero(BinaryOp::Greater);
        assert_eq!(
            operations(&[0x1a, 0x9d, 0xff, 0xff, 0xb1]),
            [
                Op::Load(Kind::Int, 0),
                Op::If(condition, 0),
                Op::Return(None)
            ]
        );
        let error = |code: &[u8]| decode(code).unwrap_err();
        let nowhere = Problem::Damaged("a jump leads to no instruction");
        assert_eq!(error(&[0xa7, 0, 1]), nowhere);
        assert_eq!(error(&[0xa7, 0xff, 0xff]), nowhere);
        assert_eq!(error(&[0xa7, 0, 9]), nowhere);
        let endless = Problem::Damaged("the code of a method has no end");
        assert_eq!(error(&[0x00]), endless);
        assert_eq!(error(&[0xff]), UNKNOWN);
    }

    #[test]
    fn switches_have_limits() {
        let table = |low: i32, high: i32| {
            let mut code = vec![0xaa, 0, 0, 0, 0, 0, 0, 20];
            code.extend(low.to_be_bytes());
            code.extend(high.to_be_bytes());
            code.extend(20_i32.to_be_bytes());
            code.push(0xb1);
            decode(&code)
        };
        assert!(table(7, 7).is_ok());
        for (low, high) in [(1, 0), (i32::MIN, i32::MAX), (0, 1000)] {
            let error = table(low, high).unwrap_err();
            assert_eq!(error, Problem::Damaged("a `switch` has an invalid size"));
        }
    }
}
