//! Random numbers for secrets.

use std::io;

/// Returns random bytes that nobody can predict.
///
/// # Errors
///
/// Fails if the operating system cannot provide them.
#[cfg(windows)]
#[allow(unsafe_code, reason = "calls the operating system")]
pub fn random() -> io::Result<[u8; 8]> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        /// The documented name is `RtlGenRandom`.
        #[link_name = "SystemFunction036"]
        fn generate(bytes: *mut u8, count: u32) -> u8;
    }
    let mut bytes = [0; 8];
    // SAFETY: the pointer is to as many bytes as the function writes.
    let is_done = unsafe { generate(bytes.as_mut_ptr(), 8) };
    if is_done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(bytes)
}

/// Returns random bytes that nobody can predict.
///
/// # Errors
///
/// Fails if the operating system cannot provide them.
#[cfg(not(windows))]
pub fn random() -> io::Result<[u8; 8]> {
    use std::io::Read;

    let mut bytes = [0; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::random;

    #[test]
    fn numbers_differ() {
        let numbers: Vec<_> = (0..4).map(|_| random().unwrap()).collect();
        assert!(numbers.iter().all(|number| *number != [0; 8]));
        assert!(numbers[0] != numbers[1] && numbers[1] != numbers[2] && numbers[2] != numbers[3]);
    }
}
