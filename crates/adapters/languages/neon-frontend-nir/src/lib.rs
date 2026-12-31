//! The frontend for NIR text, for hand-written programs and tests.
//!
//! It is also the smallest example of a [`Frontend`]; see
//! `docs/adding-a-language.md`.

use neon_compiler::Tracer;
use neon_compiler::ports::{Frontend, FrontendError, Language, Source};
use neon_nir::Module;

/// NIR text as a source language.
#[derive(Debug, Clone, Copy, Default)]
pub struct Nir;

impl Frontend for Nir {
    fn language(&self) -> Language {
        Language {
            name: "NIR",
            extensions: &["nir"],
        }
    }

    fn compile(&self, source: &Source<'_>, tracer: &Tracer<'_>) -> Result<Module, FrontendError> {
        let text = source.text()?;
        let module = tracer
            .stage("parse", || neon_nir::parse_module(text))
            .map_err(|error| FrontendError::At {
                file: None,
                line: error.line,
                column: error.column,
                message: error.kind.to_string(),
            })?;
        // The user wrote the module, so its errors are not internal ones.
        neon_nir::verify_module(&module)
            .map_err(|errors| FrontendError::Invalid(errors.to_string()))?;
        Ok(module)
    }
}
