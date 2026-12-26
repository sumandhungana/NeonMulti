//! The compilation pipeline: chooses a frontend by file extension and runs every
//! stage from source code to a native executable.

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use neon_nir::Module;

pub use neon_linker::EXECUTABLE_SUFFIX;

/// Why a file could not be compiled.
#[derive(Debug)]
#[non_exhaustive]
pub enum CompileError {
    /// A file could not be read or written.
    File(PathBuf, io::Error),
    /// No frontend handles files with this extension.
    UnknownLanguage(PathBuf),
    /// The Java frontend rejected the file.
    Java(PathBuf, neon_frontend_java::JavaError),
    /// The file is not valid NIR text.
    Nir(PathBuf, neon_nir::ParseError),
    /// The module in the file breaks a rule of NIR.
    Verify(PathBuf, neon_nir::VerifyErrors),
    /// A frontend produced an invalid program. This is a bug in NeonMulti.
    Internal(String),
    /// LLVM IR could not be generated.
    Codegen(neon_codegen_llvm::CodegenError),
    /// The program has no function to start with.
    MissingMain(PathBuf),
    /// The executable could not be linked.
    Link(neon_linker::LinkError),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path, error) => write!(f, "{}: {error}", path.display()),
            Self::UnknownLanguage(path) => write!(
                f,
                "{}: unknown file type; expected .java or .nir",
                path.display()
            ),
            Self::Java(path, error) => write!(f, "{}:{error}", path.display()),
            Self::Nir(path, error) => write!(f, "{}:{error}", path.display()),
            Self::Verify(path, errors) => write!(f, "{}:\n{errors}", path.display()),
            Self::Internal(message) => write!(f, "internal compiler error: {message}"),
            Self::Codegen(error) => error.fmt(f),
            Self::MissingMain(path) => write!(
                f,
                "{}: no entry point; Java needs `public static void main(String[] args)`, \
                 NIR a function `main`",
                path.display()
            ),
            Self::Link(error) => error.fmt(f),
        }
    }
}

impl Error for CompileError {}

/// The stack for compiling, in bytes. The main thread's is only 1 MB on Windows,
/// too little for unoptimized builds of the recursive stages. Frontends limit how
/// deeply code can nest, so this is always enough.
const STACK_SIZE: usize = 16 << 20;

/// Compiles a source file to verified NIR.
///
/// # Errors
///
/// Fails if the file cannot be read or has errors.
pub fn compile_to_nir(path: &Path) -> Result<Module, CompileError> {
    thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn_scoped(scope, || compile_on_this_thread(path))
            .map_err(|error| CompileError::Internal(format!("cannot start a thread: {error}")))?
            .join()
            .unwrap_or_else(|_| Err(CompileError::Internal("the compiler panicked".to_owned())))
    })
}

fn compile_on_this_thread(path: &Path) -> Result<Module, CompileError> {
    let read = || fs::read_to_string(path).map_err(|error| CompileError::File(path.into(), error));
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("java") => {
            let program = neon_frontend_java::compile(&path.to_string_lossy(), &read()?)
                .map_err(|error| CompileError::Java(path.into(), error))?;
            let module = neon_hir::lower(&program)
                .map_err(|error| CompileError::Internal(error.to_string()))?;
            neon_nir::verify_module(&module)
                .map_err(|errors| CompileError::Internal(errors.to_string()))?;
            Ok(module)
        }
        Some("nir") => {
            let module = neon_nir::parse_module(&read()?)
                .map_err(|error| CompileError::Nir(path.into(), error))?;
            neon_nir::verify_module(&module)
                .map_err(|errors| CompileError::Verify(path.into(), errors))?;
            Ok(module)
        }
        _ => Err(CompileError::UnknownLanguage(path.into())),
    }
}

/// Compiles a source file to LLVM IR.
///
/// # Errors
///
/// Fails if the file cannot be read, has errors or uses features that the
/// backend does not support.
pub fn compile_to_llvm(path: &Path) -> Result<String, CompileError> {
    neon_codegen_llvm::generate(&compile_to_nir(path)?).map_err(CompileError::Codegen)
}

/// Compiles a source file to a native executable.
///
/// # Errors
///
/// Fails if any stage does. An existing file at `output` may then be gone.
pub fn build(path: &Path, output: &Path) -> Result<(), CompileError> {
    let module = compile_to_nir(path)?;
    let has_main = module.functions().iter().any(|f| f.name == "main");
    if !has_main {
        return Err(CompileError::MissingMain(path.into()));
    }
    let ir = neon_codegen_llvm::generate(&module).map_err(CompileError::Codegen)?;
    let directory = TemporaryDirectory::new()?;
    let ir_path = directory.path().join("module.ll");
    fs::write(&ir_path, ir).map_err(|error| CompileError::File(ir_path.clone(), error))?;
    neon_linker::link(&ir_path, output).map_err(CompileError::Link)
}

/// A new directory that is deleted with its contents when this value is dropped.
#[derive(Debug)]
pub struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    /// Creates the directory.
    ///
    /// # Errors
    ///
    /// Fails if the operating system does not allow it.
    pub fn new() -> Result<Self, CompileError> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        loop {
            let count = COUNT.fetch_add(1, Ordering::Relaxed);
            let name = format!("neon-{}-{count}", std::process::id());
            let path = std::env::temp_dir().join(name);
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                // Left over from a process that was killed.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(CompileError::File(path, error)),
            }
        }
    }

    /// Returns the path of the directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
