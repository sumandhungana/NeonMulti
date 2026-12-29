//! Errors in Go source code.

use std::error::Error;
use std::fmt;

/// What kind of problem a [`GoError`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoErrorKind {
    /// The text does not follow Go's grammar.
    Syntax,
    /// The program breaks another rule of the language.
    Semantic,
    /// The program may be valid, but uses a feature that is not supported yet.
    Unsupported,
}

/// A problem in Go source code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoError {
    /// The kind of problem.
    pub kind: GoErrorKind,
    /// A description. For unsupported features, just the feature.
    pub message: String,
    /// The line, starting at 1.
    pub line: u32,
    /// The column in characters, starting at 1.
    pub column: u32,
}

impl fmt::Display for GoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.description())
    }
}

impl Error for GoError {}

impl GoError {
    /// Describes the problem without its position.
    pub(crate) fn description(&self) -> String {
        match self.kind {
            GoErrorKind::Syntax | GoErrorKind::Semantic => self.message.clone(),
            GoErrorKind::Unsupported => format!("not supported yet: {}", self.message),
        }
    }
}

/// A place in the source code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Position {
    pub(crate) line: u32,
    pub(crate) column: u32,
    /// Whether this is a place in the library instead of the program.
    pub(crate) is_library: bool,
}

impl Position {
    /// For code that the compiler creates.
    pub(crate) const LIBRARY: Self = Self {
        line: 1,
        column: 1,
        is_library: true,
    };

    pub(crate) fn syntax<T>(self, message: impl Into<String>) -> Result<T, GoError> {
        Err(self.error(GoErrorKind::Syntax, message))
    }

    pub(crate) fn semantic<T>(self, message: impl Into<String>) -> Result<T, GoError> {
        Err(self.error(GoErrorKind::Semantic, message))
    }

    pub(crate) fn unsupported<T>(self, feature: impl Into<String>) -> Result<T, GoError> {
        Err(self.error(GoErrorKind::Unsupported, feature))
    }

    fn error(self, kind: GoErrorKind, message: impl Into<String>) -> GoError {
        GoError {
            kind,
            message: message.into(),
            line: self.line,
            column: self.column,
        }
    }
}
