//! Neon Intermediate Representation (NIR).
//!
//! NIR is the typed SSA contract between language frontends and native code
//! generation. It is independent of source languages, operating systems,
//! processor architectures and code generation backends.
//!
//! A [`Module`] owns heap type definitions and [`Function`]s; a function owns
//! its SSA values and [`BasicBlock`]s; a block is a list of [`Instruction`]s
//! ended by one [`Terminator`]. Control-flow merges use block parameters rather
//! than phi instructions.
//!
//! Construction is deliberately permissive so that passes can work in steps.
//! [`verify_module`] decides whether a module is well formed, and must succeed
//! before code generation. The textual form is produced through
//! [`Display`](std::fmt::Display) and read back by [`parse_module`].
//!
//! ```
//! use neon_nir::{
//!     Constant, Function, InstructionKind, Module, Signature, TerminatorKind, Type, verify_module,
//! };
//!
//! let mut main = Function::new("main", Signature::new([], Some(Type::I32)));
//! let entry = main.add_block("entry");
//! let result = main.push_value(entry, InstructionKind::Const(Constant::I32(0)), Type::I32);
//! main.set_value_name(result, "result");
//! main.set_terminator(entry, TerminatorKind::Return(Some(result)));
//!
//! let mut module = Module::new("hello");
//! module.add_function(main);
//!
//! verify_module(&module)?;
//! println!("{module}");
//! # Ok::<(), neon_nir::VerifyErrors>(())
//! ```

mod cfg;
mod function;
mod id;
mod instruction;
mod lex;
mod metadata;
mod module;
mod parse;
mod print;
mod types;
mod verify;

pub use function::{BasicBlock, Function, FunctionKind, Signature, ValueData};
pub use id::{
    BlockId, DataId, FieldIndex, FunctionId, GlobalId, HeapTypeId, SourceFileId, ValueId,
};
pub use instruction::{
    BinaryOp, Constant, ConvertOp, FloatPredicate, Instruction, InstructionKind, IntPredicate,
    JumpTarget, Terminator, TerminatorKind,
};
pub use metadata::{ModuleMetadata, NirVersion, SourceLocation};
pub use module::{Data, Global, Module};
pub use parse::{ParseError, ParseErrorKind, parse_module};
pub use types::{Field, HeapType, HeapTypeKind, Type};
pub use verify::{VerifyError, VerifyErrorKind, VerifyErrors, verify_module};
