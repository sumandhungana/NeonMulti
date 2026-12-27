//! Turns LLVM IR into a native executable by running `clang`, which also links
//! the NeonMulti runtime into it.

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::{
    fs,
    sync::atomic::{AtomicU32, Ordering},
};

use neon_compiler::ports::{AdapterError, Linker};

/// `clang` as the linker, taking LLVM IR.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clang;

impl Linker for Clang {
    fn name(&self) -> &'static str {
        "clang"
    }

    fn link(&self, code: &str, output: &Path) -> Result<(), AdapterError> {
        let directory = TemporaryDirectory::new()?;
        let ir = directory.path().join("module.ll");
        fs::write(&ir, code)?;
        let processors = thread::available_parallelism().map_or(1, NonZero::get);
        if code.len() >= LARGE && HOST.can_split && processors >= 4 {
            // If this fails, perhaps because `clang` came without its linker, the usual way
            // finds out what is wrong.
            if link(&ir, output, &split(processors.min(MOST_PARTS))).is_ok() {
                return Ok(());
            }
        }
        Ok(link(&ir, output, &[])?)
    }
}

/// From how many bytes of LLVM IR on it pays off to generate machine code on several
/// processors. Smaller programs are finished sooner without.
const LARGE: usize = 1 << 20;

/// More parts than this hardly save time.
const MOST_PARTS: usize = 8;

/// The options for optimizing the whole program first and then generating machine code for
/// several parts of it at the same time. The linker does both.
fn split(parts: usize) -> Vec<String> {
    let mut options: Vec<String> = ["-flto", "-fuse-ld=lld", "-Xclang", "-disable-llvm-passes"]
        .map(str::to_owned)
        .into();
    options.push(format!("-Wl,-Xlink=/opt:lldltopartitions={parts}"));
    options
}

/// A new directory that is deleted with its contents when this value is dropped.
#[derive(Debug)]
pub struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    /// Creates the directory.
    ///
    /// # Errors
    ///
    /// Fails if the operating system does not allow it.
    pub fn new() -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        loop {
            let count = COUNT.fetch_add(1, Ordering::Relaxed);
            let name = format!("neon-{}-{count}", std::process::id());
            let path = env::temp_dir().join(name);
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                // Left over from a process that was killed.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Returns the path of the directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Names the `clang` executable to use instead of the one on the search path.
pub const CLANG_VARIABLE: &str = "NEON_CLANG";

/// Names the runtime library to link instead of the one next to the compiler.
pub const RUNTIME_VARIABLE: &str = "NEON_RUNTIME";

/// Why an executable could not be produced.
#[derive(Debug)]
#[non_exhaustive]
pub enum LinkError {
    /// The runtime library is not at the expected path.
    MissingRuntime(PathBuf),
    /// `clang` could not be started.
    Start {
        /// The program that was tried.
        clang: PathBuf,
        /// What went wrong.
        error: io::Error,
    },
    /// `clang` reported errors, given as text.
    Clang(String),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingRuntime(path) => write!(
                f,
                "runtime library not found at {}; install neon again, or run `cargo build \
                 --workspace` if you build it yourself",
                path.display()
            ),
            Self::Start { clang, error } => write!(
                f,
                "cannot run {}: {error}; install neon from its package, which includes clang, \
                 or set {CLANG_VARIABLE}",
                clang.display()
            ),
            Self::Clang(output) => write!(f, "clang failed:\n{output}"),
        }
    }
}

impl Error for LinkError {}

/// The platform that executables are produced for.
///
/// This is always the one the compiler itself was built for, because that is what
/// the runtime library next to it was built for.
struct Target {
    triple: &'static str,
    runtime: &'static str,
    libraries: &'static [&'static str],
    /// Whether [`split`] works. Only tested where it is set.
    can_split: bool,
}

const HOST: Target = if cfg!(all(windows, target_env = "msvc")) {
    Target {
        triple: if cfg!(target_arch = "aarch64") {
            "aarch64-pc-windows-msvc"
        } else {
            "x86_64-pc-windows-msvc"
        },
        runtime: "neon_runtime.lib",
        libraries: WINDOWS_LIBRARIES,
        can_split: false,
    }
} else if cfg!(windows) {
    Target {
        triple: if cfg!(target_arch = "aarch64") {
            "aarch64-w64-windows-gnu"
        } else {
            "x86_64-w64-windows-gnu"
        },
        runtime: "libneon_runtime.a",
        libraries: MINGW_LIBRARIES,
        can_split: true,
    }
} else if cfg!(target_os = "macos") {
    Target {
        triple: if cfg!(target_arch = "aarch64") {
            "arm64-apple-macosx11.0.0"
        } else {
            "x86_64-apple-macosx11.0.0"
        },
        runtime: "libneon_runtime.a",
        libraries: &[],
        can_split: false,
    }
} else {
    Target {
        triple: if cfg!(target_arch = "aarch64") {
            "aarch64-unknown-linux-gnu"
        } else {
            "x86_64-unknown-linux-gnu"
        },
        runtime: "libneon_runtime.a",
        libraries: &["-lpthread", "-ldl", "-lm"],
        can_split: false,
    }
};

/// What the Rust standard library inside the runtime needs.
const WINDOWS_LIBRARIES: &[&str] = &[
    "-lkernel32",
    "-lntdll",
    "-luserenv",
    "-lws2_32",
    "-ldbghelp",
    "-lsynchronization",
];

/// Like [`WINDOWS_LIBRARIES`], but with the compiler's own support libraries linked
/// statically, since users do not have them.
const MINGW_LIBRARIES: &[&str] = &[
    "-static",
    "-lkernel32",
    "-lntdll",
    "-luserenv",
    "-lws2_32",
    "-ldbghelp",
    "-lsynchronization",
];

/// The suffix of executable file names, such as `.exe`.
pub const EXECUTABLE_SUFFIX: &str = env::consts::EXE_SUFFIX;

/// Finds the `clang` that is installed along with the compiler: in the folder `toolchain`
/// next to the one with the compiler's executable.
fn bundled_clang(program: &Path) -> Option<PathBuf> {
    let clang = program
        .parent()?
        .parent()?
        .join("toolchain")
        .join("bin")
        .join(format!("clang{EXECUTABLE_SUFFIX}"));
    clang.is_file().then_some(clang)
}

/// Compiles the LLVM IR file `ir` and links it into the executable `output`.
fn link(ir: &Path, output: &Path, options: &[String]) -> Result<(), LinkError> {
    let runtime = match env::var_os(RUNTIME_VARIABLE) {
        Some(path) => PathBuf::from(path),
        None => env::current_exe()
            .unwrap_or_default()
            .with_file_name(HOST.runtime),
    };
    if !runtime.is_file() {
        return Err(LinkError::MissingRuntime(runtime));
    }
    let clang = match env::var_os(CLANG_VARIABLE) {
        Some(path) => PathBuf::from(path),
        None => env::current_exe()
            .ok()
            .and_then(|program| bundled_clang(&program))
            .unwrap_or_else(|| "clang".into()),
    };

    let mut target = OsString::from("--target=");
    target.push(HOST.triple);
    let result = Command::new(&clang)
        .arg(target)
        // The IR names no target on purpose; clang fills it in.
        .args(["-O2", "-Wno-override-module"])
        .args(options)
        .arg(ir)
        .arg(&runtime)
        .args(HOST.libraries)
        .arg("-o")
        .arg(output)
        .output()
        .map_err(|error| LinkError::Start { clang, error })?;
    if result.status.success() {
        Ok(())
    } else {
        let output = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        Err(LinkError::Clang(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_clang_in_the_installed_package() {
        let directory = TemporaryDirectory::new().unwrap();
        let program = directory.path().join("bin").join("neon");
        assert_eq!(bundled_clang(&program), None);
        let tools = directory.path().join("toolchain").join("bin");
        fs::create_dir_all(&tools).unwrap();
        let clang = tools.join(format!("clang{EXECUTABLE_SUFFIX}"));
        fs::write(&clang, "").unwrap();
        assert_eq!(bundled_clang(&program), Some(clang));
        assert_eq!(bundled_clang(Path::new("neon")), None);
    }
}
