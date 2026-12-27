//! Threads, for all languages.

use std::sync::{Mutex, PoisonError};

use neon_scheduler::{State, ThreadId};

use crate::array::Reference;

/// The function of compiled code that new threads call.
static ENTRY: Mutex<Option<extern "C" fn()>> = Mutex::new(None);

pub(crate) fn set_entry(entry: Option<extern "C" fn()>) {
    *ENTRY.lock().unwrap_or_else(PoisonError::into_inner) = entry;
}

fn id(number: i32) -> ThreadId {
    // There is no thread 0.
    ThreadId(u32::try_from(number).unwrap_or(0))
}

/// Implements `neon_abi::runtime::PAUSE_REQUESTED`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_pause_requested() -> i32 {
    neon_scheduler::neon_pause_flag.load(std::sync::atomic::Ordering::Relaxed)
}

/// Implements `neon_abi::runtime::THREAD_PAUSE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_pause() {
    neon_scheduler::pause();
}

/// Implements `neon_abi::runtime::THREAD_START`.
///
/// # Safety
///
/// `object` must be a managed object or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_thread_start(object: Reference, is_daemon: i32) -> i32 {
    let entry = *ENTRY.lock().unwrap_or_else(PoisonError::into_inner);
    let (Some(object), Some(entry)) = (object, entry) else {
        return 0;
    };
    // SAFETY: guaranteed by the caller, and the function came from compiled code.
    let id = unsafe { neon_scheduler::start(object.cast(), is_daemon != 0, entry) };
    id.and_then(|id| i32::try_from(id.0).ok()).unwrap_or(0)
}

/// Implements `neon_abi::runtime::THREAD_CURRENT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_current() -> Reference {
    neon_scheduler::current().1.map(std::ptr::NonNull::cast)
}

/// Implements `neon_abi::runtime::THREAD_SLEEP`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_sleep(nanoseconds: i64) -> i32 {
    neon_scheduler::sleep(u64::try_from(nanoseconds).unwrap_or(0)).into()
}

/// Implements `neon_abi::runtime::THREAD_JOIN`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_join(thread: i32, nanoseconds: i64) -> i32 {
    neon_scheduler::join(id(thread), u64::try_from(nanoseconds).ok()).into()
}

/// Implements `neon_abi::runtime::THREAD_INTERRUPT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_interrupt(thread: i32) {
    neon_scheduler::interrupt(id(thread));
}

/// Implements `neon_abi::runtime::THREAD_INTERRUPTED`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_interrupted(thread: i32, is_forgotten: i32) -> i32 {
    neon_scheduler::is_interrupted(id(thread), is_forgotten != 0).into()
}

/// Implements `neon_abi::runtime::THREAD_STATE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_state(thread: i32) -> i32 {
    match neon_scheduler::state(id(thread)) {
        State::Ended => 0,
        State::Active => 1,
        State::Waiting { has_limit } => 2 + i32::from(has_limit),
    }
}

/// Implements `neon_abi::runtime::THREAD_FINISH`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_finish() {
    neon_scheduler::finish();
}
