---
name: add-language
description: Add a source language such as Go, Rust, Python or JavaScript to NeonMulti, or extend an existing frontend with a new language feature. Use when asked to support, compile or integrate another programming language.
argument-hint: "[language]"
---

# Add a language

Follow `docs/adding-a-language.md`. It has the steps, a complete minimal frontend and
what each planned language still needs. In addition:

1. Check there whether the language can work at all yet. If it needs a missing part of
   the runtime, say so before writing code.
2. Agree on the first subset with the user. It has to end in programs that run.
3. Settle in what way the semantics differ from NIR: integer overflow, division,
   shifts, conversions, evaluation order, initialization order. Take them from the
   language's specification.
4. Build the frontend, register it, and add a `docs/<language>.md` like
   `docs/java.md`: what works, known differences, plan.
5. Test against the language's own implementation. Besides fixed programs, generate
   random ones and compare the output; for Java, this found errors that no
   hand-written test did.
6. Update the tables in `README.md` and `docs/architecture.md`.
7. Finish with the `check-workspace` skill.
