//! The Java frontend: turns Java source code into HIR.
//!
//! It supports a subset of Java 17: static methods, local variables of the
//! primitive types, all operators on them, structured control flow, and
//! `System.out.print` and `println`, including text joined with `+`. Everything
//! else is reported as an error, never compiled to something approximate.

mod ast;
mod check;
mod error;
mod fold;
mod lexer;
mod parser;
mod types;

pub use error::{JavaError, JavaErrorKind};

/// Compiles the source code of one Java file. `path` is used for source
/// locations only.
///
/// The program starts with the first class that has a `main` method, as with
/// `java File.java`; it has no entry function if there is none.
///
/// Nesting is limited, but code at the limit needs up to 3 MB of stack in
/// unoptimized builds. `neon-compiler` provides that.
///
/// # Errors
///
/// Returns the first problem found.
pub fn compile(path: &str, source: &str) -> Result<neon_hir::Program, JavaError> {
    let tokens = lexer::tokenize(source)?;
    let classes = parser::parse(tokens)?;
    check::check(path, &classes)
}
