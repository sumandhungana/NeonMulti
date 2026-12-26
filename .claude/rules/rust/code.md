---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
---

# Rust rules

- Prefer clear, maintainable Rust.
- Use explicit error types.
- Avoid unnecessary cloning.
- Avoid unsafe Rust unless required for a documented low-level operation.
- Encapsulate unsafe code behind safe interfaces.
- Keep public APIs documented.
- Use meaningful type names.
- Avoid overly generic abstractions.
- Run cargo fmt, cargo clippy and cargo test.

The workspace denies `unsafe_code`. A crate that needs it opts in at the smallest
scope, with a `SAFETY` comment. Crates inherit package fields and lints from the
root `Cargo.toml`.
