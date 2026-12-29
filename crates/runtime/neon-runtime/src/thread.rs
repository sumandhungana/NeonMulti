//! Threads, for all languages.

use std::sync::{Mutex, PoisonError};

use neon_scheduler::{State, ThreadId, Waited};

use crate::array::Reference;

/// The function of compiled code that new threads call.
static ENTRY: Mutex<Option<extern "C" fn()>> = Mutex::new(None);

pub(crate) fn set_entry(entry: Option<extern "C" fn()>) {
    *ENTRY.lock().unwrap_or_else(PoisonError::into_inner) = entry;
}

pub(crate) fn entry() -> Option<extern "C" fn()> {
    *ENTRY.lock().unwrap_or_else(PoisonError::into_inner)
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
    let (Some(object), Some(entry)) = (object, entry()) else {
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
        State::Blocked => 4,
    }
}

/// Implements `neon_abi::runtime::THREAD_FINISH`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_thread_finish() {
    neon_scheduler::finish();
}

// A reference to a lock must be to a managed object or null, which does nothing. Only its
// address matters.

/// Implements `neon_abi::runtime::MONITOR_ENTER`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_monitor_enter(object: Reference) {
    if let Some(object) = object {
        neon_scheduler::enter(object.cast());
    }
}

/// Implements `neon_abi::runtime::MONITOR_EXIT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_monitor_exit(object: Reference) -> i32 {
    object
        .is_some_and(|object| neon_scheduler::exit(object.cast()))
        .into()
}

/// Implements `neon_abi::runtime::MONITOR_WAIT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_monitor_wait(object: Reference, nanoseconds: i64) -> i32 {
    let limit = u64::try_from(nanoseconds).ok();
    match object.map(|object| neon_scheduler::wait(object.cast(), limit)) {
        Some(Waited::Done) => 0,
        Some(Waited::Interrupted) => 1,
        Some(Waited::NotOwner) | None => 2,
    }
}

/// Implements `neon_abi::runtime::MONITOR_NOTIFY`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_monitor_notify(object: Reference, is_for_all: i32) -> i32 {
    object
        .is_some_and(|object| neon_scheduler::notify(object.cast(), is_for_all != 0))
        .into()
}

/// Implements `neon_abi::runtime::MONITOR_HELD`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_monitor_held(object: Reference) -> i32 {
    object
        .is_some_and(|object| neon_scheduler::holds(object.cast()))
        .into()
}

/// Implements `neon_abi::runtime::CLASS_BEGIN`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_class_begin(class: i32) {
    neon_scheduler::begin_class(class.cast_unsigned());
}

/// Implements `neon_abi::runtime::CLASS_END`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_class_end(class: i32, has_failed: i32) {
    neon_scheduler::end_class(class.cast_unsigned(), has_failed != 0);
}

/// Implements `neon_abi::runtime::CLASS_WAIT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_class_wait(class: i32) -> i32 {
    (!neon_scheduler::wait_for_class(class.cast_unsigned())).into()
}
