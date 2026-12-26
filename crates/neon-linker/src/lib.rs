//! Turns LLVM IR into a native executable by running `clang`, which also links
//! the NeonMulti runtime into it.

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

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
                "runtime library not found at {}; run `cargo build` or set {RUNTIME_VARIABLE}",
                path.display()
            ),
            Self::Start { clang, error } => write!(
                f,
                "cannot run {}: {error}; install clang or set {CLANG_VARIABLE}",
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

/// Compiles the LLVM IR file `ir` and links it into the executable `output`.
///
/// # Errors
///
/// Fails if `clang` or the runtime library is missing, or if `clang` reports an
/// error.
pub fn link(ir: &Path, output: &Path) -> Result<(), LinkError> {
    let runtime = match env::var_os(RUNTIME_VARIABLE) {
        Some(path) => PathBuf::from(path),
        None => env::current_exe()
            .unwrap_or_default()
            .with_file_name(HOST.runtime),
    };
    if !runtime.is_file() {
        return Err(LinkError::MissingRuntime(runtime));
    }
    let clang = PathBuf::from(env::var_os(CLANG_VARIABLE).unwrap_or_else(|| "clang".into()));

    let mut target = OsString::from("--target=");
    target.push(HOST.triple);
    let result = Command::new(&clang)
        .arg(target)
        // The IR names no target on purpose; clang fills it in.
        .args(["-O2", "-Wno-override-module"])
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
