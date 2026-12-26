//! Generates textual LLVM IR from NIR.
//!
//! NIR defines the behavior of every operation, while LLVM leaves several of the
//! same cases undefined. This crate adds the checks and adjustments that close
//! the gap, so the result may be optimized freely.
//!
//! Managed objects and arrays are not supported yet, since there is no managed
//! heap to put them on.

mod emit;

use std::error::Error;
use std::fmt;

use neon_compiler::ports::{AdapterError, CodeGenerator};
use neon_nir::{Module, VerifyErrors};

/// LLVM as a code generator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Llvm;

impl CodeGenerator for Llvm {
    fn name(&self) -> &'static str {
        "llvm"
    }

    fn generate(&self, module: &Module) -> Result<String, AdapterError> {
        Ok(generate(module)?)
    }
}

/// Why LLVM IR cannot be generated for a module.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CodegenError {
    /// The module is not well formed.
    Invalid(VerifyErrors),
    /// The module uses a feature that this backend does not support yet.
    Unsupported {
        /// The function that uses it.
        function: String,
        /// The feature.
        feature: &'static str,
    },
    /// The function `main` is not a definition of type `() -> i32`.
    InvalidMain,
    /// A runtime function is unknown or declared with the wrong signature.
    InvalidRuntimeFunction(String),
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(errors) => errors.fmt(f),
            Self::Unsupported { function, feature } => {
                write!(f, "function `{function}`: {feature} not supported yet")
            }
            Self::InvalidMain => {
                f.write_str("function `main` must be defined with the signature () -> i32")
            }
            Self::InvalidRuntimeFunction(name) => write!(
                f,
                "the runtime has no function `{name}` with the declared signature"
            ),
        }
    }
}

impl Error for CodegenError {}

/// Generates LLVM IR for a module.
///
/// The function `main`, if there is one, becomes the program's entry point. All
/// other definitions are private to the result. The result names no target, so
/// that one can be chosen when it is compiled.
///
/// # Errors
///
/// Fails if the module does not verify or uses unsupported features.
pub fn generate(module: &Module) -> Result<String, CodegenError> {
    neon_nir::verify_module(module).map_err(CodegenError::Invalid)?;
    emit::module(module)
}
