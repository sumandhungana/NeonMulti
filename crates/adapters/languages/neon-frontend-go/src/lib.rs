//! The Go frontend: turns Go source code into HIR.
//!
//! It supports the first steps of `docs/go.md`: functions, also as values, numbers, strings,
//! arrays, slices, maps, structures, pointers, methods, interfaces, generic code, panics, exact constants, structured control flow and
//! `fmt.Println`. Everything else is reported as an
//! error, never compiled to something approximate.

mod ast;
mod channels;
mod check;
mod error;
mod format;
mod functions;
mod generics;
mod helpers;
mod interfaces;
mod lexer;
mod lists;
mod maps;
mod number;
mod packages;
mod panics;
mod parser;
mod places;
mod selection;
mod statements;
mod types;
mod values;

use neon_compiler::Tracer;
use neon_compiler::ports::{Frontend, FrontendError, Language, Source};

pub use error::{GoError, GoErrorKind};

/// Go as a source language.
#[derive(Debug, Clone, Copy, Default)]
pub struct Go;

impl Frontend for Go {
    fn language(&self) -> Language {
        Language {
            name: "Go",
            extensions: &["go"],
        }
    }

    fn compile(
        &self,
        source: &Source<'_>,
        tracer: &Tracer<'_>,
    ) -> Result<neon_nir::Module, FrontendError> {
        let at = |error: GoError| FrontendError::At {
            file: None,
            line: error.line as usize,
            column: error.column as usize,
            message: error.description(),
        };
        let file = tracer
            .stage("parse", || {
                parser::parse(lexer::tokenize(source.text, false)?)
            })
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

/// Compiles the source code of a program that consists of one file. `path` is used for source
/// locations only.
///
/// Nesting is limited, but code at the limit needs several megabytes of stack in unoptimized
/// builds. `neon-compiler` provides that.
///
/// # Errors
///
/// Returns the first problem found.
pub fn compile(path: &str, source: &str) -> Result<neon_hir::Program, GoError> {
    let file = parser::parse(lexer::tokenize(source, false)?)?;
    check::check(path, &file)
}
