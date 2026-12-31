//! The ports: what the application needs from the outside, as traits.
//!
//! To support another source language, implement [`Frontend`]. See
//! `docs/adding-a-language.md`.

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use neon_nir::Module;

use crate::Tracer;

/// A source language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// The name shown to users, such as `Java`.
    pub name: &'static str,
    /// The file extensions, without the dot.
    pub extensions: &'static [&'static str],
}

/// A program to compile.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// The path, used to choose the language and in messages.
    pub path: &'a Path,
    /// The contents, which are not text in every language.
    pub contents: &'a [u8],
    /// Where to find the other files of the program.
    pub files: &'a dyn Files,
}

impl<'a> Source<'a> {
    /// The contents as text.
    ///
    /// # Errors
    ///
    /// Fails if they are not in UTF-8.
    pub fn text(&self) -> Result<&'a str, FrontendError> {
        std::str::from_utf8(self.contents).map_err(|_| FrontendError::Invalid(NOT_TEXT.to_owned()))
    }
}

const NOT_TEXT: &str = "the file is not in UTF-8";

/// Gives a frontend access to source files.
pub trait Files: fmt::Debug + Sync {
    /// Reads a file.
    ///
    /// # Errors
    ///
    /// Fails if there is no such file, or it cannot be read.
    fn read(&self, path: &Path) -> Result<Vec<u8>, AdapterError>;

    /// Reads a file that must be text.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read, or is not in UTF-8.
    fn read_text(&self, path: &Path) -> Result<String, AdapterError> {
        String::from_utf8(self.read(path)?)
            .map_err(|_| format!("{}: {NOT_TEXT}", path.display()).into())
    }

    /// Lists the names of the files and folders in a folder, exactly as they are spelled. There
    /// are none if the folder does not exist or cannot be read. An empty path means the current
    /// folder.
    fn list(&self, folder: &Path) -> Vec<String>;

    /// The path with the names of all folders around it, if they can be known. By default, it
    /// stays as it is.
    fn absolute(&self, path: &Path) -> PathBuf {
        path.to_owned()
    }
}

/// No other files, for programs of a single one.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoFiles;

impl Files for NoFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AdapterError> {
        Err(format!("{}: there are no other files", path.display()).into())
    }

    fn list(&self, _: &Path) -> Vec<String> {
        Vec::new()
    }
}

/// Why a frontend rejected a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontendError {
    /// A problem at one place in the source code.
    At {
        /// The file, or `None` for the one that the compiler was asked to compile.
        file: Option<PathBuf>,
        /// The line, starting at 1.
        line: usize,
        /// The column, starting at 1.
        column: usize,
        /// A description for the user.
        message: String,
    },
    /// A problem without a single place.
    Invalid(String),
    /// A bug in the frontend.
    Internal(String),
}

impl fmt::Display for FrontendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::At {
                line,
                column,
                message,
                ..
            } => write!(f, "{line}:{column}: {message}"),
            Self::Invalid(message) => write!(f, " {message}"),
            Self::Internal(message) => f.write_str(message),
        }
    }
}

impl Error for FrontendError {}

/// Compiles one source language to NIR.
pub trait Frontend: Sync {
    /// Describes the language.
    fn language(&self) -> Language;

    /// Whether a program can start with this file. It need not be valid otherwise. This is how the
    /// first file of a project is found, so languages without projects need not answer.
    fn can_start(&self, _source: &Source<'_>) -> bool {
        false
    }

    /// Compiles a program. If it can be run, the module has a function `main`.
    ///
    /// Run each stage through `tracer`, so that users can follow it. This is
    /// called on a thread with 16 MB of stack.
    ///
    /// # Errors
    ///
    /// Fails if the program has errors or uses unsupported features.
    fn compile(&self, source: &Source<'_>, tracer: &Tracer<'_>) -> Result<Module, FrontendError>;
}

/// An error from an adapter, with a message for the user.
pub type AdapterError = Box<dyn Error + Send + Sync>;

/// Turns verified NIR into code that a [`Linker`] understands.
pub trait CodeGenerator {
    /// The name shown in traces.
    fn name(&self) -> &'static str;

    /// Generates code.
    ///
    /// # Errors
    ///
    /// Fails if the module uses features that the generator does not support.
    fn generate(&self, module: &Module) -> Result<String, AdapterError>;
}

/// Turns generated code into an executable that includes the runtime.
pub trait Linker {
    /// The name shown in traces.
    fn name(&self) -> &'static str;

    /// Creates the executable `output`.
    ///
    /// # Errors
    ///
    /// Fails if the tools it needs are missing or report an error.
    fn link(&self, code: &str, output: &Path) -> Result<(), AdapterError>;
}

/// Something that happened during compilation.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event<'a> {
    /// The language of a program was determined.
    Language {
        /// The language.
        language: Language,
        /// The program.
        path: &'a Path,
    },
    /// A stage ended, successfully or not.
    Stage {
        /// The name of the stage.
        name: &'static str,
        /// How long it took.
        duration: Duration,
    },
    /// Something that the program could do is not supported. The program ends if it gets there.
    Unsupported {
        /// What it is, and where.
        description: &'a str,
    },
}

/// Learns what happens during compilation.
pub trait Observer: Sync {
    /// Called for each event, in order.
    fn notify(&self, event: &Event<'_>);
}

/// An observer that ignores everything.
#[derive(Debug, Clone, Copy, Default)]
pub struct Silent;

impl Observer for Silent {
    fn notify(&self, _: &Event<'_>) {}
}
