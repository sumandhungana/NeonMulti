//! Creates much more than fits in memory. All of this shares one heap, so it is a single test.

#![allow(unsafe_code, reason = "reads and writes managed objects")]

use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use neon_gc::{HeapType, HeapTypeKind, allocate, collect_at_every, protect, reserved, start};

/// An object with a reference and a number.
#[repr(C)]
struct Node {
    header: u64,
    next: *mut Node,
    number: u64,
}

fn node(next: *mut Node, number: u64) -> *mut Node {
    let _root = NonNull::new(next.cast()).map(protect);
    let node = allocate(size_of::<Node>(), 0).unwrap().cast::<Node>();
    // SAFETY: the object is new and has this layout.
    unsafe {
        assert!((*node.as_ptr()).next.is_null());
        (*node.as_ptr()).next = next;
        (*node.as_ptr()).number = number;
    }
    node.as_ptr()
}

/// Checks a list whose numbers count down to 0.
fn check(mut list: *mut Node, length: u64) {
    for number in (0..length).rev() {
        // SAFETY: the list is still reachable, so its objects exist.
        let node = unsafe { &*list };
        assert_eq!(node.number, number);
        list = node.next;
    }
    assert!(list.is_null());
}

#[test]
fn keeps_what_is_needed_and_reuses_the_rest() {
    let offsets = [8_u64];
    let types = [HeapType {
        kind: HeapTypeKind::OBJECT,
        reference_count: 1,
        references: offsets.as_ptr(),
    }];
    let global = AtomicPtr::<u8>::new(null_mut());
    let globals = [&raw const global];
    // SAFETY: these outlive all uses of the collector, and nodes are laid out like this.
    unsafe { start(types.as_ptr(), types.len(), globals.as_ptr(), globals.len()) };

    let list = |length: u64| (0..length).fold(null_mut(), node);
    // Following a list this long must not need a stack.
    let kept = list(300_000);
    global.store(kept.cast(), Ordering::Relaxed);
    // This creates 2.4 GB.
    for _ in 0..1000 {
        list(100_000);
    }
    check(kept, 300_000);
    assert!(reserved() < 100 << 20, "{}", reserved());

    // New objects take the place of others as soon as these are not needed.
    global.store(null_mut(), Ordering::Relaxed);
    collect_at_every(1);
    check(list(2000), 2000);
}
