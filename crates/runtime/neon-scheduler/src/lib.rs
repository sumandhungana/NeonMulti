//! Threads that take turns, as decided in ADR 18.
//!
//! Every thread is one of the operating system, but only the one whose turn it is runs compiled
//! code or touches managed objects. It gives up its turn when it waits, and in [`pause`], which
//! compiled code calls from its loops once [`neon_pause_flag`] is set. The references that
//! a thread needs are kept for the garbage collector meanwhile.
//!
//! Goroutines are something else: they share one thread, as decided in ADR 21. A program has either
//! of them. [`goroutines`] contains all functions for them.
//!
//! What belongs to a thread in one language, such as the calls for a stack trace, is up to the
//! code that calls the functions here.

#![allow(
    unsafe_code,
    reason = "shares a variable with compiled code and calls it"
)]

pub mod goroutines;
mod turns;

use std::ptr::NonNull;
use std::sync::atomic::AtomicI32;

pub use turns::{
    State, ThreadId, Waited, begin_class, current, decide_turns, end_class, enter, exit, finish,
    holds, interrupt, is_interrupted, join, notify, outside, pause, seed, sleep, start, state,
    time, wait, wait_for_class,
};

/// Whether another thread wants to have its turn. Compiled code reads this in its loops, and
/// accesses it by this name.
#[allow(non_upper_case_globals, reason = "the name is part of the ABI")]
#[unsafe(no_mangle)]
pub static neon_pause_flag: AtomicI32 = AtomicI32::new(0);

/// A managed object that represents a thread.
pub type Object = NonNull<u8>;

#[cfg(test)]
mod tests {
    #[test]
    fn names_match_the_abi() {
        assert_eq!(stringify!(neon_pause_flag), neon_abi::layout::PAUSE_FLAG);
        let _ = &super::neon_pause_flag;
    }
}
