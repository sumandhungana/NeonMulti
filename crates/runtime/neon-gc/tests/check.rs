//! Plays the part of compiled code. All of this shares one heap, so it is a single test.

#![allow(unsafe_code, reason = "reads and writes managed objects")]

use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use neon_abi::layout::{ARRAY_ELEMENTS, ARRAY_LENGTH};
use neon_gc::{Error, HeapType, HeapTypeKind, allocate, check, protect, start};

const NODE: u32 = 0;
const NODES: u32 = 1;
const VALUES: u32 = 2;

fn field(object: NonNull<u8>, offset: u64) -> NonNull<*mut u8> {
    // SAFETY: only used for offsets within objects.
    unsafe { object.add(usize::try_from(offset).unwrap()).cast() }
}

/// The lower half of the header.
fn header(object: NonNull<u8>) -> u32 {
    // SAFETY: memory of objects is never given back.
    unsafe { object.cast().read() }
}

#[test]
fn overwrites_objects_that_cannot_be_reached_and_finds_references_to_them() {
    let offsets = [8_u64, 24];
    let types = [
        (HeapTypeKind::OBJECT, 2),
        (HeapTypeKind::REFERENCES, 0),
        (HeapTypeKind::VALUES, 0),
    ]
    .map(|(kind, reference_count)| HeapType {
        kind,
        reference_count,
        references: offsets.as_ptr(),
    });
    let global = AtomicPtr::<u8>::new(null_mut());
    let globals = [&raw const global];
    // SAFETY: these outlive all uses of the collector, and the objects below are laid out
    // like this.
    unsafe { start(types.as_ptr(), types.len(), globals.as_ptr(), globals.len()) };
    check::turn_on(1);

    let node = || allocate(32, NODE).unwrap();
    let first = node();
    let root = protect(first);
    let array = allocate(16 + 2 * 8, NODES).unwrap();
    // SAFETY: the fields are within the objects.
    unsafe {
        field(array, ARRAY_LENGTH).cast::<i64>().write(2);
        field(first, 24).write(array.as_ptr());
    }
    let element = node();
    // SAFETY: as above.
    unsafe { field(array, ARRAY_ELEMENTS + 8).write(element.as_ptr()) };
    let values = allocate(24, VALUES).unwrap();
    // SAFETY: as above. This is a value that looks like nothing the collector knows.
    unsafe { field(values, ARRAY_ELEMENTS).cast::<u64>().write(12345) };
    global.store(values.as_ptr(), Ordering::Relaxed);
    let lost = node();
    let _ = node();

    assert_eq!(header(first), NODE);
    assert_eq!(header(array), NODES);
    assert_eq!(header(element), NODE);
    assert_eq!(header(values), VALUES);
    assert_eq!(header(lost).to_ne_bytes(), [0xdd; 4]);

    // A reference that the collector did not know about comes back.
    // SAFETY: as above.
    unsafe { field(element, 8).write(lost.as_ptr()) };
    let problem = allocate(32, NODE).unwrap_err();
    let Error::Broken(text) = &problem else {
        panic!("{problem}");
    };
    assert!(text.contains("which could not be reached before"), "{text}");

    // Without the root, nothing leads to the objects any more.
    drop(root);
    let _ = node();
    assert_ne!(header(first), NODE);
    assert_ne!(header(element), NODE);
    assert_eq!(header(values), VALUES);
}
