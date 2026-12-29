//! For systems without support. No fiber can be created there.

/// A stack with the code that runs on it.
#[derive(Debug, Clone, Copy)]
pub enum Fiber {}

/// Makes the current thread able to change to other stacks. Returns `None` if the system cannot.
#[must_use]
pub fn enter() -> Option<Fiber> {
    None
}

/// Creates a stack that has room for `size` bytes. Returns `None` if the system cannot.
#[must_use]
pub fn create(_size: usize, _run: extern "C" fn()) -> Option<Fiber> {
    None
}

/// Continues on another stack.
///
/// # Safety
///
/// Nothing, because there are no fibers.
#[allow(unsafe_code, reason = "must be like the function for other systems")]
pub unsafe fn switch(fiber: Fiber) {
    match fiber {}
}

/// Frees a stack.
///
/// # Safety
///
/// Nothing, because there are no fibers.
#[allow(unsafe_code, reason = "must be like the function for other systems")]
pub unsafe fn delete(fiber: Fiber) {
    match fiber {}
}

/// Ends the process with a message and an exit code when a stack is full.
pub fn report_overflow(_message: &'static str, _code: u32) {}
