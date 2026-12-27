//! Verifies that compiled code reports every reference that it still uses.
//!
//! At every so many allocations, the check follows all known references and overwrites each
//! object that they do not lead to. If a program still used one of these, its reference was
//! missing: the program then behaves differently, or the check finds the reference to the
//! overwritten object later. Nothing is freed while the check is on, so that no new object can
//! hide the mistake.

use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::layout::HEADER_CONSTANT;
use crate::{Error, collect, heap, roots};

/// What objects that nothing refers to are overwritten with. As a type or an address, it is
/// invalid.
const OVERWRITTEN: u8 = 0xdd;

struct Objects {
    /// The sizes of objects by their addresses.
    known: HashMap<usize, usize>,
    overwritten: HashSet<usize>,
}

static OBJECTS: Mutex<Option<Objects>> = Mutex::new(None);

/// Turns the check on, for all objects that are created from now on, at every so many
/// allocations. It makes programs very slow, and memory is not freed.
pub fn turn_on(interval: u64) {
    collect::never_collect();
    *objects() = Some(Objects {
        known: HashMap::new(),
        overwritten: HashSet::new(),
    });
    crate::collect_at_every(interval);
}

fn objects() -> MutexGuard<'static, Option<Objects>> {
    OBJECTS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn is_on() -> bool {
    objects().is_some()
}

pub(crate) fn overwrite_unreachable() -> Result<(), Error> {
    objects()
        .as_mut()
        .map_or(Ok(()), Objects::overwrite_unreachable)
}

pub(crate) fn add(object: NonNull<u8>, size: usize) {
    if let Some(objects) = &mut *objects() {
        let address = object.as_ptr().expose_provenance();
        objects.known.insert(address, size);
    }
}

impl Objects {
    fn overwrite_unreachable(&mut self) -> Result<(), Error> {
        let mut reached = HashSet::new();
        let mut pending = Vec::new();
        for (kind, references) in [
            ("the stack", roots::roots().collect::<Vec<_>>()),
            ("a global variable", heap::globals().collect()),
        ] {
            for reference in references {
                self.reach(reference, &mut reached, &mut pending)
                    .map_err(|problem| Error::Broken(format!("{kind} {problem}")))?;
            }
        }
        while let Some(object) = pending.pop() {
            let mut result = Ok(());
            // SAFETY: only addresses of known objects are pending.
            let is_valid = unsafe {
                heap::for_each_reference(object, |reference| {
                    if result.is_ok() {
                        result = self.reach(reference, &mut reached, &mut pending);
                    }
                })
            };
            result.map_err(|problem| Error::Broken(format!("an object {problem}")))?;
            if !is_valid {
                return Err(Error::Broken("an object has no valid type".to_owned()));
            }
        }
        let overwritten = &mut self.overwritten;
        self.known.retain(|&address, &mut size| {
            let is_reached = reached.contains(&address);
            if !is_reached {
                overwritten.insert(address);
                let object = std::ptr::with_exposed_provenance_mut::<u8>(address);
                // SAFETY: the object has this size, and nothing uses it any more.
                unsafe { object.write_bytes(OVERWRITTEN, size) };
            }
            is_reached
        });
        Ok(())
    }

    /// Notes that an object can be reached.
    fn reach(
        &self,
        object: *mut u8,
        reached: &mut HashSet<usize>,
        pending: &mut Vec<*mut u8>,
    ) -> Result<(), String> {
        let address = object.addr();
        if object.is_null() || reached.contains(&address) {
            return Ok(());
        }
        if self.known.contains_key(&address) {
            reached.insert(address);
            pending.push(object);
            return Ok(());
        }
        if self.overwritten.contains(&address) {
            return Err(format!(
                "refers to the object at {address:#x}, which could not be reached before"
            ));
        }
        if !address.is_multiple_of(neon_memory::ALIGNMENT) || address >> 47 != 0 {
            return Err(format!("contains {address:#x}, which is no address"));
        }
        // SAFETY: all references that are not to objects on the heap are to constants, which
        // also start with a header.
        let header = unsafe { object.cast::<u64>().read() };
        if header & HEADER_CONSTANT == 0 {
            return Err(format!("refers to {address:#x}, where there is no object"));
        }
        Ok(())
    }
}
