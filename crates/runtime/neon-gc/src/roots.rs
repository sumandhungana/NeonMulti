//! The stack of references that compiled code keeps. All threads take turns in using it.

use std::collections::BTreeMap;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::layout::ROOT_CAPACITY;

/// A managed reference that can be null.
type Slot = AtomicPtr<u8>;

/// Memory for the stack of references. Compiled code accesses it by this name.
#[allow(non_upper_case_globals, reason = "the name is part of the ABI")]
#[unsafe(no_mangle)]
pub static neon_roots: [Slot; ROOT_CAPACITY] =
    [const { AtomicPtr::new(null_mut()) }; ROOT_CAPACITY];

/// The first unused element of [`neon_roots`]. A function of compiled code moves it up when it
/// starts, after filling the elements below, and back when it returns.
#[allow(non_upper_case_globals, reason = "the name is part of the ABI")]
#[unsafe(no_mangle)]
pub static neon_root_top: AtomicPtr<Slot> =
    AtomicPtr::new((&raw const neon_roots).cast_mut().cast());

/// The references of threads that do not run at the moment, by their numbers.
static SUSPENDED: Mutex<BTreeMap<u32, Vec<usize>>> = Mutex::new(BTreeMap::new());

fn suspended() -> MutexGuard<'static, BTreeMap<u32, Vec<usize>>> {
    SUSPENDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The references of the thread that runs.
fn current() -> impl Iterator<Item = *mut u8> {
    let start = neon_roots.as_ptr().addr();
    let used = (neon_root_top.load(Ordering::Relaxed).addr() - start) / size_of::<Slot>();
    neon_roots
        .iter()
        .take(used)
        .map(|slot| slot.load(Ordering::Relaxed))
}

/// The references in use by all threads.
pub(crate) fn roots() -> Vec<*mut u8> {
    let mut roots: Vec<*mut u8> = current().collect();
    for references in suspended().values() {
        let references = references.iter();
        roots.extend(
            references.map(|&address| std::ptr::with_exposed_provenance_mut::<u8>(address)),
        );
    }
    if let Some(others) = OTHERS.get() {
        others(&mut |address| roots.push(std::ptr::with_exposed_provenance_mut(address)));
    }
    roots
}

/// Calls a function for each reference in a list that someone else keeps.
pub type Others = fn(&mut dyn FnMut(usize));

static OTHERS: OnceLock<Others> = OnceLock::new();

/// Tells the collector about references that [`take_roots`] moved elsewhere. It calls the function
/// at each collection. Only the first call counts.
pub fn add_others(others: Others) {
    let _ = OTHERS.set(others);
}

/// Moves the references in use to a list, so that another stack can have the place. Whoever keeps
/// the list must tell the collector; see [`add_others`].
pub fn take_roots(references: &mut Vec<usize>) {
    references.clear();
    references.extend(current().map(|reference| reference.expose_provenance()));
    forget_roots();
}

/// Puts the references of a list back to where they were. No others may be in use.
pub fn restore_roots(references: &[usize]) {
    for (slot, &address) in neon_roots.iter().zip(references) {
        let reference = std::ptr::with_exposed_provenance_mut(address);
        slot.store(reference, Ordering::Relaxed);
    }
    let start = (&raw const neon_roots).cast_mut().cast::<Slot>();
    neon_root_top.store(start.wrapping_add(references.len()), Ordering::Relaxed);
}

/// Keeps the references of the current thread elsewhere, so that another one can use the stack.
/// The thread must not run until [`resume`] is called for it.
pub fn suspend(thread: u32) {
    let references = current().map(|reference| reference.expose_provenance());
    suspended().insert(thread, references.collect());
    forget_roots();
}

/// Prepares a new thread, which keeps an object alive while it exists.
pub fn suspend_new(thread: u32, object: NonNull<u8>) {
    suspended().insert(thread, vec![object.as_ptr().expose_provenance()]);
}

/// Puts the references of a thread back to where they were. The stack must be empty.
pub fn resume(thread: u32) {
    let references = suspended().remove(&thread).unwrap_or_default();
    restore_roots(&references);
}

/// Removes all references of the current thread, at its end.
pub fn forget_roots() {
    let start = (&raw const neon_roots).cast_mut().cast();
    neon_root_top.store(start, Ordering::Relaxed);
}

/// Keeps an object alive until it is dropped, for code of the runtime that creates several.
/// Must be dropped in the reverse order of creation, as variables are.
#[derive(Debug)]
#[must_use = "the object is only protected as long as this exists"]
pub struct Root {
    previous: *mut Slot,
}

/// Keeps an object alive while the result exists.
pub fn protect(object: NonNull<u8>) -> Root {
    let previous = neon_root_top.load(Ordering::Relaxed);
    let position = (previous.addr() - neon_roots.as_ptr().addr()) / size_of::<Slot>();
    // Compiled code leaves room for this; see `neon_abi::layout::ROOT_RESERVE`.
    neon_roots[position].store(object.as_ptr(), Ordering::Relaxed);
    neon_root_top.store(previous.wrapping_add(1), Ordering::Relaxed);
    Root { previous }
}

impl Drop for Root {
    fn drop(&mut self) {
        neon_root_top.store(self.previous, Ordering::Relaxed);
    }
}
