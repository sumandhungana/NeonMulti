//! What compiled code says about managed objects.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use crate::layout::{ARRAY_ELEMENTS, ARRAY_LENGTH, HeapType, HeapTypeKind};

static TYPES: AtomicPtr<HeapType> = AtomicPtr::new(null_mut());
static TYPE_COUNT: AtomicUsize = AtomicUsize::new(0);
static GLOBALS: AtomicPtr<*const AtomicPtr<u8>> = AtomicPtr::new(null_mut());
static GLOBAL_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Tells the collector about the types of a program and its global variables that hold
/// references.
///
/// # Safety
///
/// `types` and `globals` must point to that many descriptions and addresses of variables,
/// which never change. All objects with a type number must be laid out as described. This
/// must be called once, before any object is created.
pub unsafe fn start(
    types: *const HeapType,
    type_count: usize,
    globals: *const *const AtomicPtr<u8>,
    global_count: usize,
) {
    TYPES.store(types.cast_mut(), Ordering::Relaxed);
    TYPE_COUNT.store(type_count, Ordering::Relaxed);
    GLOBALS.store(globals.cast_mut(), Ordering::Relaxed);
    GLOBAL_COUNT.store(global_count, Ordering::Relaxed);
}

/// The references in global variables.
pub(crate) fn globals() -> impl Iterator<Item = *mut u8> {
    let globals = GLOBALS.load(Ordering::Relaxed);
    let count = GLOBAL_COUNT.load(Ordering::Relaxed);
    // SAFETY: `start` requires that there are this many addresses of variables.
    (0..count).map(move |index| unsafe { (**globals.add(index)).load(Ordering::Relaxed) })
}

/// Calls a function with each reference in an object, including null. Returns `false` if the
/// object has no valid type.
///
/// # Safety
///
/// `object` must be the address of a managed object.
pub(crate) unsafe fn for_each_reference(object: *mut u8, mut visit: impl FnMut(*mut u8)) -> bool {
    // SAFETY: every object starts with a header, whose lower half is the type.
    let number = unsafe { object.cast::<u32>().read() } as usize;
    if number >= TYPE_COUNT.load(Ordering::Relaxed) {
        return false;
    }
    // SAFETY: the description exists, and the object is laid out like it says. The fields and
    // elements that are references are aligned like them.
    unsafe {
        let ty = &*TYPES.load(Ordering::Relaxed).add(number);
        match ty.kind {
            HeapTypeKind::OBJECT => {
                for index in 0..ty.reference_count {
                    let offset = *ty.references.add(index as usize) as usize;
                    visit(object.add(offset).cast::<*mut u8>().read());
                }
            }
            HeapTypeKind::REFERENCES => {
                let length = object.add(ARRAY_LENGTH).cast::<i64>().read();
                let elements = object.add(ARRAY_ELEMENTS).cast::<*mut u8>();
                for index in 0..usize::try_from(length).unwrap_or(0) {
                    visit(elements.add(index).read());
                }
            }
            _ => {}
        }
    }
    true
}
