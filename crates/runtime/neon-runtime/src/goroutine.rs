//! Goroutines, for Go.

use neon_platform::{exit, fiber};
use neon_scheduler::goroutines::{self, Error};

use crate::array::Reference;
use crate::print_error;
use crate::thread::entry;

fn fail(error: Error) -> ! {
    print_error(match error {
        Error::Deadlock => "fatal error: all goroutines are asleep - deadlock!\n",
        Error::NoStack if cfg!(windows) => {
            "fatal error: there is not enough memory for another goroutine\n"
        }
        Error::NoStack => "fatal error: goroutines are not supported on this system yet\n",
    });
    exit(2)
}

/// Implements `neon_abi::runtime::GO_START`.
///
/// # Safety
///
/// `function` must be a managed object or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_start(function: Reference) {
    let (Some(function), Some(entry)) = (function, entry()) else {
        return;
    };
    goroutines::on_failure(fail);
    fiber::report_overflow("fatal error: stack overflow\n", 2);
    // SAFETY: guaranteed by the caller, and the entry came from compiled code.
    if let Err(error) = unsafe { goroutines::start(function.cast(), entry) } {
        fail(error);
    }
}

/// Implements `neon_abi::runtime::GO_FUNCTION`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_function() -> Reference {
    goroutines::function().map(std::ptr::NonNull::cast)
}

/// Implements `neon_abi::runtime::GO_PAUSE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_pause() {
    goroutines::pause();
}

/// Implements `neon_abi::runtime::GO_YIELD`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_yield() {
    goroutines::give_turn();
}

/// Implements `neon_abi::runtime::GO_SLEEP`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_sleep(nanoseconds: i64) {
    if let Ok(nanoseconds) = u64::try_from(nanoseconds) {
        goroutines::sleep(nanoseconds);
    }
}

/// Implements `neon_abi::runtime::GO_CURRENT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_current() -> i64 {
    goroutines::current() as i64
}

/// Implements `neon_abi::runtime::GO_WAKE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_wake(goroutine: i64) {
    if let Ok(goroutine) = usize::try_from(goroutine) {
        goroutines::wake(goroutine);
    }
}

/// Implements `neon_abi::runtime::GO_WAIT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_wait() {
    if let Err(error) = goroutines::wait() {
        fail(error);
    }
}
