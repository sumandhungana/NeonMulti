//! The Java frontend: turns Java source code into HIR.
//!
//! It supports a subset of Java 17: classes, interfaces, enums, records, generics and
//! lambda expressions, strings and arrays, local variables of the primitive types, all operators on them,
//! structured control flow, exceptions, `Math` and the wrapper classes, and
//! `System.out.print` and `println`, including text joined with `+`. Everything else is
//! reported as an error, never compiled to something approximate.

mod ast;
mod calls;
mod check;
mod classes;
mod error;
mod exceptions;
mod fold;
mod generics;
mod lambdas;
mod lexer;
mod parser;
mod places;
mod statements;
mod text;
mod types;
mod values;

use neon_compiler::Tracer;
use neon_compiler::ports::{Frontend, FrontendError, Language, Source};

pub use error::{JavaError, JavaErrorKind};

/// Java as a source language.
#[derive(Debug, Clone, Copy, Default)]
pub struct Java;

impl Frontend for Java {
    fn language(&self) -> Language {
        Language {
            name: "Java",
            extensions: &["java"],
        }
    }

    fn compile(
        &self,
        source: &Source<'_>,
        tracer: &Tracer<'_>,
    ) -> Result<neon_nir::Module, FrontendError> {
        let at = |error: JavaError| FrontendError::At {
            line: error.line as usize,
            column: error.column as usize,
            message: error.description(),
        };
        let file = tracer
            .stage("parse", || parser::parse(lexer::tokenize(source.text)?))
            .map_err(at)?;
        let path = source.path.to_string_lossy();
        let program = tracer
            .stage("check", || check::check(&path, &file))
            .map_err(at)?;
        tracer
            .stage("lower", || neon_hir::lower(&program))
            .map_err(|error| FrontendError::Internal(error.to_string()))
    }
}

/// Compiles the source code of one Java file. `path` is used for source
/// locations only.
///
/// The program starts with the first class that has a `main` method, as with
/// `java File.java`; it has no entry functions if there is none.
///
/// Nesting is limited, but code at the limit needs up to 3 MB of stack in
/// unoptimized builds. `neon-compiler` provides that.
///
/// # Errors
///
/// Returns the first problem found.
pub fn compile(path: &str, source: &str) -> Result<neon_hir::Program, JavaError> {
    let tokens = lexer::tokenize(source)?;
    let file = parser::parse(tokens)?;
    check::check(path, &file)
}
