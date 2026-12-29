//! Stacks that a thread changes between by itself, as decided in ADR 21.
//!
//! Only Windows is supported so far, with its own fibers.

#[cfg(windows)]
#[path = "fiber/windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "fiber/other.rs"]
mod system;

pub use system::{Fiber, create, delete, enter, report_overflow, switch};
