---
name: check-workspace
description: Run the full NeonMulti validation (format, lints, tests, docs, minimum Rust version). Use before calling any Rust change finished, before committing, or when asked whether the workspace is healthy.
---

# Check the workspace

Run from the repository root:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

Then run the tests that compile and execute programs. They need `clang`, on the
path or named by `NEON_CLANG`, and the runtime library that the first command
builds:

```sh
cargo build --workspace --locked
cargo test -p neon-cli --test execution --locked -- --ignored
```

If a compiled program misbehaves in a way that depends on memory, run it with the
environment variable `NEON_GC_CHECK=1`. It overwrites every object that the garbage
collector could free, at each allocation, and reports references to them.
`NEON_GC_INTERVAL=1` frees and reuses memory at each allocation instead.
For programs with threads, `NEON_TURNS=<number>` repeats one order of turns exactly.

`--locked` fails if a dependency change has not reached `Cargo.lock`. If the
change was intended, run `cargo check` once without it.

If the change uses recent language or library features, also test with the
`rust-version` in the root `Cargo.toml`, using a separate target directory:

```sh
CARGO_TARGET_DIR=target/msrv cargo +<rust-version> test --workspace --locked
```

Report which commands ran and the number of tests passed and failed. If a tool is
missing, say which checks were skipped; do not report them as passing. Fix the
cause of a failure rather than allowing a lint or weakening a test.
