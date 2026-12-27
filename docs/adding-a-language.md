# Adding a language

A language is one crate that implements the `Frontend` port. Nothing in the core,
the application or the backend has to change, unless the language needs something
that NIR cannot express.

The example adds "Tiny", whose programs consist of a number to print.

## 1. Create the crate

`crates/adapters/languages/neon-frontend-tiny/Cargo.toml`:

```toml
[package]
name = "neon-frontend-tiny"
description = "NeonMulti Tiny frontend"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
publish.workspace = true

[lints]
workspace = true

[dependencies]
neon-abi.workspace = true
neon-compiler.workspace = true
neon-hir.workspace = true
neon-nir.workspace = true
```

The workspace finds crates in this folder by itself. Add the crate to
`[workspace.dependencies]` in the root `Cargo.toml`:

```toml
neon-frontend-tiny = { path = "crates/adapters/languages/neon-frontend-tiny" }
```

## 2. Implement the port

`src/lib.rs`:

```rust
//! The Tiny frontend.

use neon_abi::runtime;
use neon_compiler::Tracer;
use neon_compiler::ports::{Frontend, FrontendError, Language, Source};
use neon_hir::{Expression, ExpressionKind, Function, FunctionIndex, Program, Statement};
use neon_nir::{Constant, Module, Type};

/// Tiny as a source language.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tiny;

impl Frontend for Tiny {
    fn language(&self) -> Language {
        Language {
            name: "Tiny",
            extensions: &["tiny"],
        }
    }

    fn compile(&self, source: &Source<'_>, tracer: &Tracer<'_>) -> Result<Module, FrontendError> {
        // Text to syntax tree. Here the tree is just a number.
        let number: i64 = tracer
            .stage("parse", || source.text.trim().parse())
            .map_err(|_| FrontendError::At {
                line: 1,
                column: 1,
                message: "expected a number".to_owned(),
            })?;

        // Syntax tree to HIR. A real language checks its types and rules here.
        let program = tracer.stage("check", || program(number));

        // HIR to NIR is the same for every language.
        tracer
            .stage("lower", || neon_hir::lower(&program))
            .map_err(|error| FrontendError::Internal(error.to_string()))
    }
}

fn program(number: i64) -> Program {
    let argument = Expression {
        ty: Some(Type::I64),
        kind: ExpressionKind::Constant(Constant::I64(number)),
        location: None,
    };
    let print = Expression {
        ty: None,
        kind: ExpressionKind::RuntimeCall(&runtime::PRINT_I64, vec![argument]),
        location: None,
    };
    let start = Function {
        name: "start".to_owned(),
        parameter_count: 0,
        locals: Vec::new(),
        result: None,
        body: vec![Statement::Expression(print)],
    };
    Program {
        name: "tiny".to_owned(),
        source_files: Vec::new(),
        heap_types: Vec::new(),
        globals: Vec::new(),
        functions: vec![start],
        entry: vec![FunctionIndex(0)],
    }
}
```

## 3. Register it

1. Add `neon-frontend-tiny.workspace = true` to the dependencies of `neon-cli`.
2. In `crates/adapters/cli/neon-cli/src/languages.rs`, add `Box::new(Tiny)` to
   `frontends()`. If the language is in `PLANNED`, remove it there.

## 4. Try it

```text
> neon run --trace answer.tiny
[neon] language Tiny (answer.tiny)
[neon] parse    0.0 ms
[neon] check    0.0 ms
[neon] lower    0.0 ms
[neon] verify   0.0 ms
[neon] llvm     0.0 ms
[neon] clang    180.0 ms
42
```

## 5. Grow it

Use `neon-frontend-java` as the model for a complete frontend: `lexer.rs`,
`parser.rs`, then the checker that produces HIR.

- **Start small and complete.** Take a subset through to running programs before
  widening it. Report everything else as "not supported yet"; never compile it to
  something approximate.
- **Keep the language's semantics.** NIR integers wrap and trap on division by zero.
  If the language does something else, produce HIR that does it, such as
  `CheckedDivide`.
- **Limit nesting,** so that hostile input cannot exhaust the 16 MB stack.
- **Compare with the original.** Generate the expected output of test programs with
  the language's own implementation, and put them in
  `crates/adapters/cli/neon-cli/tests/programs`.

### When something is missing

| The language needs | Then |
|---|---|
| Managed objects | Nothing. The backend tells the garbage collector about all references. Functions of the runtime that create several objects use `neon_gc::protect` |
| A library function | Write it in the language itself where possible, as `library/lang.java` does. Otherwise add it to `neon_abi::runtime` and `neon-runtime` |
| A control structure or operator | Express it with existing HIR. Extend HIR if several languages would use it |
| A new kind of operation | Extend NIR, following the `change-nir` skill. It must make sense for more than one language |

### What to expect of the planned languages

| Language | Fits today | Needs first |
|---|---|---|
| Go | Functions, integers, floats, loops, `switch`, arrays, structs | Unsigned conversions, slices, interfaces, a scheduler for goroutines |
| Rust | Functions, integers, loops, `match` on integers | Unsigned conversions, structs in memory, generics, borrow checking |
| Python | Very little, since every value is an object and types are only known at run time | Type information at run time, garbage collection and dynamic operations in the runtime |
| JavaScript | Like Python | Like Python, and an event loop |

Go is therefore the most natural second language. Python and JavaScript have to wait
for type information at run time (step J4b in [java.md](java.md)) and a garbage
collector.
