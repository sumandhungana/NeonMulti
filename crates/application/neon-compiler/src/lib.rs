//! The application layer: compiles a program by driving adapters through ports.
//!
//! [`Compiler`] knows the order of the stages, but no source language, code
//! generator or linker. Those are adapters that implement the traits in
//! [`ports`]; the program that uses this crate chooses which to plug in.
//!
//! ```text
//! Source -> Frontend -> NIR -> verify -> CodeGenerator -> Linker -> executable
//!           (port)                       (port)           (port)
//! ```
//!
//! This crate reads and writes no files and starts no processes.

pub mod ports;
mod trace;

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::thread;

use neon_nir::Module;

use ports::{
    AdapterError, CodeGenerator, Event, Frontend, FrontendError, Linker, Observer, Source,
};
pub use trace::Tracer;

/// Why a program could not be compiled.
#[derive(Debug)]
#[non_exhaustive]
pub enum CompileError {
    /// No frontend handles files with this extension.
    UnknownLanguage {
        /// The source file.
        path: PathBuf,
        /// The extensions that some frontend handles.
        supported: Vec<&'static str>,
    },
    /// The frontend rejected the program.
    Frontend(PathBuf, FrontendError),
    /// A frontend produced an invalid module. This is a bug in NeonMulti.
    Internal(String),
    /// The program has no function to start with.
    MissingMain(PathBuf),
    /// The code generator failed.
    Generate(AdapterError),
    /// The linker failed.
    Link(AdapterError),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLanguage { path, supported } => write!(
                f,
                "{}: unknown language; supported file types: .{}",
                path.display(),
                supported.join(", .")
            ),
            Self::Frontend(_, FrontendError::Internal(message)) | Self::Internal(message) => {
                write!(f, "internal compiler error: {message}")
            }
            Self::Frontend(path, error) => {
                let path = match error {
                    FrontendError::At {
                        file: Some(file), ..
                    } => file,
                    _ => path,
                };
                write!(f, "{}:{error}", path.display())
            }
            Self::MissingMain(path) => {
                write!(f, "{}: the program has no entry point", path.display())
            }
            Self::Generate(error) | Self::Link(error) => error.fmt(f),
        }
    }
}

impl Error for CompileError {}

/// The stack for compiling, in bytes. The main thread's is only 1 MB on Windows,
/// too little for unoptimized builds of recursive frontends. Those limit how
/// deeply code can nest, so this is always enough.
const STACK_SIZE: usize = 16 << 20;

/// The compilation pipeline with its adapters plugged in.
pub struct Compiler<'a> {
    /// The source languages, tried in order.
    pub frontends: &'a [Box<dyn Frontend>],
    /// Turns NIR into code for the linker.
    pub generator: &'a dyn CodeGenerator,
    /// Turns that code into an executable.
    pub linker: &'a dyn Linker,
    /// Learns about each stage.
    pub observer: &'a dyn Observer,
}

impl Compiler<'_> {
    /// Finds the frontend for a file by its extension.
    ///
    /// # Errors
    ///
    /// Fails if no frontend handles the extension.
    pub fn frontend_for(&self, path: &Path) -> Result<&dyn Frontend, CompileError> {
        let extension = path.extension().and_then(|extension| extension.to_str());
        self.frontends
            .iter()
            .find(|frontend| {
                extension
                    .is_some_and(|extension| frontend.language().extensions.contains(&extension))
            })
            .map(|frontend| &**frontend)
            .ok_or_else(|| CompileError::UnknownLanguage {
                path: path.into(),
                supported: self
                    .frontends
                    .iter()
                    .flat_map(|frontend| frontend.language().extensions)
                    .copied()
                    .collect(),
            })
    }

    /// Compiles a program to verified NIR.
    ///
    /// # Errors
    ///
    /// Fails if the language is unknown or the program has errors.
    pub fn to_nir(&self, source: &Source<'_>) -> Result<Module, CompileError> {
        let frontend = self.frontend_for(source.path)?;
        self.observer.notify(&Event::Language {
            language: frontend.language(),
            path: source.path,
        });
        let tracer = Tracer::new(self.observer);
        let module = thread::scope(|scope| {
            thread::Builder::new()
                .stack_size(STACK_SIZE)
                .spawn_scoped(scope, || frontend.compile(source, &tracer))
                .map_err(|error| CompileError::Internal(format!("cannot start a thread: {error}")))?
                .join()
                .map_err(|_| CompileError::Internal("the frontend panicked".to_owned()))?
                .map_err(|error| CompileError::Frontend(source.path.into(), error))
        })?;
        tracer
            .stage("verify", || neon_nir::verify_module(&module))
            .map_err(|errors| CompileError::Internal(errors.to_string()))?;
        Ok(module)
    }

    /// Compiles a program to the code that the linker takes.
    ///
    /// # Errors
    ///
    /// Fails if any stage up to code generation does.
    pub fn to_code(&self, source: &Source<'_>) -> Result<String, CompileError> {
        self.generate(&self.to_nir(source)?)
    }

    /// Compiles a program to a native executable at `output`.
    ///
    /// # Errors
    ///
    /// Fails if any stage does. An existing file at `output` may then be gone.
    pub fn build(&self, source: &Source<'_>, output: &Path) -> Result<(), CompileError> {
        let module = self.to_nir(source)?;
        if !module.functions().iter().any(|f| f.name == "main") {
            return Err(CompileError::MissingMain(source.path.into()));
        }
        let code = self.generate(&module)?;
        Tracer::new(self.observer)
            .stage(self.linker.name(), || self.linker.link(&code, output))
            .map_err(CompileError::Link)
    }

    fn generate(&self, module: &Module) -> Result<String, CompileError> {
        Tracer::new(self.observer)
            .stage(self.generator.name(), || self.generator.generate(module))
            .map_err(CompileError::Generate)
    }
}
