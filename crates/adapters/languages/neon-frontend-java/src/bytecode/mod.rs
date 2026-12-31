//! Compiled Java code as another form of source code.
//!
//! ```text
//! .jar -> class files -> declarations (AST) with bytecode as bodies -> HIR
//! ```
//!
//! Everything about classes is the same as for source code, since [`declare`] creates the same
//! declarations as the parser. Only the bodies differ: [`translate`] turns their instructions
//! into HIR.

mod class_file;
mod declare;
mod flow;
mod instructions;
mod load;
mod translate;

pub(crate) use class_file::Code;
pub(crate) use load::{is_archive, is_class};
