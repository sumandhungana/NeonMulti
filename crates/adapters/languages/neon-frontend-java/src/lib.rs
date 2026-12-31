//! The Java frontend: turns Java source code into HIR.
//!
//! It supports a subset of Java 21: classes, interfaces, enums, records, generics and
//! lambda expressions, strings and arrays, local variables of the primitive types, all operators on them,
//! structured control flow, exceptions, `Math` and the wrapper classes, and
//! `System.out.print` and `println`, including text joined with `+`. Everything else is
//! reported as an error, never compiled to something approximate.
//!
//! Programs can also be archives with compiled classes. Of those, less is supported so far.

mod ast;
mod bytecode;
mod calls;
mod check;
mod classes;
mod error;
mod exceptions;
mod files;
mod fold;
mod generics;
mod lambdas;
mod lexer;
mod packages;
mod parser;
mod patterns;
mod places;
mod statements;
mod text;
mod types;
mod values;

use std::path::Path;

use neon_compiler::Tracer;
use neon_compiler::ports::{Frontend, FrontendError, Language, NoFiles, Source};

pub use error::{JavaError, JavaErrorKind};
use files::{Files, LoadError};

/// Java as a source language.
#[derive(Debug, Clone, Copy, Default)]
pub struct Java;

impl Frontend for Java {
    fn language(&self) -> Language {
        Language {
            name: "Java",
            extensions: &["java", "jar"],
        }
    }

    fn can_start(&self, source: &Source<'_>) -> bool {
        // A project can contain archives, but they are not part of its source code.
        !bytecode::is_archive(source.path) && source.text().is_ok_and(files::has_main)
    }

    fn compile(
        &self,
        source: &Source<'_>,
        tracer: &Tracer<'_>,
    ) -> Result<neon_nir::Module, FrontendError> {
        let mut files = Files::default();
        tracer
            .stage("parse", || files.load(source))
            .map_err(|error| files.describe(error))?;
        let (program, unsupported) = tracer
            .stage("check", || check::check(&files.names(), &files.parsed))
            .map_err(|error| files.describe(LoadError::Java(error)))?;
        for description in &unsupported {
            tracer.unsupported(description);
        }
        tracer
            .stage("lower", || neon_hir::lower(&program))
            .map_err(|error| FrontendError::Internal(error.to_string()))
    }
}

/// Compiles the source code of a Java program with a single file. `path` is used for source
/// locations only.
///
/// The program starts with the first class that has a `main` method, as with
/// `java File.java`; it has no entry functions if there is none.
///
/// Nesting is limited, but code at the limit needs up to 5 MB of stack in
/// unoptimized builds. `neon-compiler` provides that.
///
/// # Errors
///
/// Returns the first problem found.
pub fn compile(path: &str, source: &str) -> Result<neon_hir::Program, JavaError> {
    let source = Source {
        path: Path::new(path),
        contents: source.as_bytes(),
        files: &NoFiles,
    };
    let mut files = Files::default();
    match files.load(&source) {
        Ok(()) => check::check(&files.names(), &files.parsed).map(|(program, _)| program),
        Err(LoadError::Java(error)) => Err(error),
        Err(LoadError::Unreadable(_)) => unreachable!("there are no other files"),
    }
}
