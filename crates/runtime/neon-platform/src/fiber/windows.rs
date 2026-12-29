//! The fibers of Windows.

#![allow(unsafe_code, reason = "calls the operating system")]

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::OnceLock;

/// Also keeps the settings for calculations with floating-point numbers.
const FLOAT_SWITCH: u32 = 1;

/// How much of each stack has memory from the start, in bytes.
const COMMITTED: usize = 4096;

/// How much of a stack is kept for [`handle_overflow`], in bytes.
const RESERVE: u32 = 16 << 10;

const STACK_OVERFLOW: u32 = 0xc000_00fd;
const STANDARD_ERROR: u32 = -12_i32 as u32;

/// The start of the system's `EXCEPTION_POINTERS`, whose first field points to the record of the
/// exception. That begins with its code.
#[repr(C)]
struct ExceptionPointers {
    code: *const u32,
}

type Run = extern "system" fn(*mut c_void);
type Handler = extern "system" fn(*const ExceptionPointers) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn ConvertThreadToFiberEx(parameter: *mut c_void, flags: u32) -> *mut c_void;
    fn CreateFiberEx(
        committed: usize,
        reserved: usize,
        flags: u32,
        run: Run,
        parameter: *mut c_void,
    ) -> *mut c_void;
    fn SwitchToFiber(fiber: *mut c_void);
    fn DeleteFiber(fiber: *mut c_void);
    fn AddVectoredExceptionHandler(is_first: u32, handler: Handler) -> *mut c_void;
    fn SetThreadStackGuarantee(bytes: *mut u32) -> i32;
    fn GetStdHandle(which: u32) -> *mut c_void;
    fn WriteFile(
        file: *mut c_void,
        bytes: *const u8,
        count: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
}

/// A stack with the code that runs on it.
#[derive(Debug, Clone, Copy)]
pub struct Fiber(NonNull<c_void>);

// SAFETY: this is only a name for the fiber. Using it is unsafe.
unsafe impl Send for Fiber {}

/// Makes the current thread able to change to other stacks, and returns a name for its own. Must
/// only be called once for a thread. Returns `None` if the system cannot.
#[must_use]
pub fn enter() -> Option<Fiber> {
    // SAFETY: this function has no requirements.
    let fiber = unsafe { ConvertThreadToFiberEx(null_mut(), FLOAT_SWITCH) };
    keep_reserve();
    NonNull::new(fiber).map(Fiber)
}

/// Creates a stack that has room for `size` bytes. The function runs there after the first
/// [`switch`] to it, and must never return. Returns `None` if there is not enough memory.
#[must_use]
pub fn create(size: usize, run: extern "C" fn()) -> Option<Fiber> {
    let parameter = run as *mut c_void;
    // SAFETY: `begin` gets the function that it expects.
    let fiber = unsafe { CreateFiberEx(COMMITTED, size, FLOAT_SWITCH, begin, parameter) };
    NonNull::new(fiber).map(Fiber)
}

extern "system" fn begin(run: *mut c_void) {
    keep_reserve();
    // SAFETY: `create` passes on a function of this type.
    let run = unsafe { std::mem::transmute::<*mut c_void, extern "C" fn()>(run) };
    run();
    // Windows would end the thread without a word.
    std::process::abort();
}

/// Continues on another stack. Returns when something changes back to the current one.
///
/// # Safety
///
/// The current thread must have called [`enter`]. The fiber must exist, belong to this thread and
/// not be the current one.
pub unsafe fn switch(fiber: Fiber) {
    // SAFETY: guaranteed by the caller.
    unsafe { SwitchToFiber(fiber.0.as_ptr()) };
}

/// Frees a stack.
///
/// # Safety
///
/// The fiber must come from [`create`] and not be the current one. Nothing may use it, or what is
/// on its stack, any more.
pub unsafe fn delete(fiber: Fiber) {
    // SAFETY: guaranteed by the caller.
    unsafe { DeleteFiber(fiber.0.as_ptr()) };
}

static OVERFLOW: OnceLock<(&str, u32)> = OnceLock::new();

/// Ends the process with a message and an exit code when a stack is full. This is for the stacks
/// of [`create`], and that of a thread that calls [`enter`]. Only the first call counts.
pub fn report_overflow(message: &'static str, code: u32) {
    if OVERFLOW.set((message, code)).is_ok() {
        // SAFETY: the function has the type that the system expects, and always exists.
        unsafe { AddVectoredExceptionHandler(1, handle_overflow) };
    }
}

/// Makes sure that the current stack has room for [`handle_overflow`] when it is full.
fn keep_reserve() {
    let mut bytes = RESERVE;
    // SAFETY: the variable exists. If this fails, there is still room for a little.
    unsafe { SetThreadStackGuarantee(&raw mut bytes) };
}

extern "system" fn handle_overflow(exception: *const ExceptionPointers) -> i32 {
    // SAFETY: the system passes on a valid description of the exception.
    let code = unsafe { *(*exception).code };
    if let (STACK_OVERFLOW, Some((message, status))) = (code, OVERFLOW.get()) {
        let length = u32::try_from(message.len()).unwrap_or(0);
        let mut written = 0;
        // Nothing else may run on this stack, so the process ends right away.
        // SAFETY: the message has this length, and the variable exists.
        unsafe {
            let file = GetStdHandle(STANDARD_ERROR);
            WriteFile(file, message.as_ptr(), length, &raw mut written, null_mut());
            TerminateProcess(GetCurrentProcess(), *status);
        }
    }
    // Someone else has to handle it.
    0
}
