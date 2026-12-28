//! Errors in Java source code.

use std::error::Error;
use std::fmt;

/// What kind of problem a [`JavaError`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaErrorKind {
    /// The text does not follow Java's grammar.
    Syntax,
    /// The program breaks another rule of the language.
    Semantic,
    /// The program may be valid, but uses a feature that is not supported yet.
    Unsupported,
}

/// A problem in Java source code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaError {
    /// The kind of problem.
    pub kind: JavaErrorKind,
    /// A description. For unsupported features, just the feature.
    pub message: String,
    /// The number of the file: 0 for the first one of the program, and so on.
    pub file: u32,
    /// The line, starting at 1.
    pub line: u32,
    /// The column in characters, starting at 1.
    pub column: u32,
    /// The file and line in the program that need this place, if it is in a library that the
    /// program uses.
    pub needed_by: Option<(u32, u32)>,
}

impl fmt::Display for JavaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.description())
    }
}

impl Error for JavaError {}

impl JavaError {
    /// Describes the problem without its position.
    pub(crate) fn description(&self) -> String {
        match self.kind {
            JavaErrorKind::Syntax | JavaErrorKind::Semantic => self.message.clone(),
            JavaErrorKind::Unsupported => format!("not supported yet: {}", self.message),
        }
    }
}

/// Stands for the library instead of the number of a file.
pub(crate) const LIBRARY_FILE: u32 = u32::MAX;

/// A place in the source code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Position {
    /// The number of the file, or [`LIBRARY_FILE`].
    pub(crate) file: u32,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

impl Position {
    pub(crate) fn syntax<T>(self, message: impl Into<String>) -> Result<T, JavaError> {
        Err(self.error(JavaErrorKind::Syntax, message))
    }

    pub(crate) fn semantic<T>(self, message: impl Into<String>) -> Result<T, JavaError> {
        Err(self.error(JavaErrorKind::Semantic, message))
    }

    pub(crate) fn unsupported<T>(self, feature: impl Into<String>) -> Result<T, JavaError> {
        Err(self.error(JavaErrorKind::Unsupported, feature))
    }

    fn error(self, kind: JavaErrorKind, message: impl Into<String>) -> JavaError {
        JavaError {
            kind,
            message: message.into(),
            file: self.file,
            line: self.line,
            column: self.column,
            needed_by: None,
        }
    }
}
