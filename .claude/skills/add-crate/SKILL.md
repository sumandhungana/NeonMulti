---
name: add-crate
description: Create a new crate in the NeonMulti workspace with the right name, dependencies and lints. Use when a milestone needs a crate that does not exist yet, such as neon-optimizer, neon-gc or neon-scheduler. For a source language, use add-language instead.
argument-hint: "[crate name]"
---

# Add a crate

1. Find the crate in `.claude/context/architecture.md`. If it is not in the plan,
   ask before adding it. Do not create crates ahead of the work that needs them.
2. Read the rules of its domain in `.claude/rules/compiler/` or
   `.claude/rules/runtime/`.
3. Decide its dependencies. Compiler and runtime crates never depend on each
   other; what they share goes in `neon-abi`. `neon-nir` stays free of workspace
   dependencies.
4. Choose the layer by `docs/architecture.md` and create
   `crates/<layer>/<name>/Cargo.toml`:

   ```toml
   [package]
   name = "<name>"
   description = "<one line>"
   version.workspace = true
   edition.workspace = true
   rust-version.workspace = true
   license.workspace = true
   publish.workspace = true

   [lints]
   workspace = true
   ```

5. The workspace finds it by its folder. Add it to `workspace.dependencies` if
   another crate uses it.
6. Start `src/lib.rs` with a `//!` comment that says what the crate is responsible
   for and what it is not.
7. Check `cargo tree --workspace`, add the crate to `docs/architecture.md`,
   and finish with the `check-workspace` skill.
