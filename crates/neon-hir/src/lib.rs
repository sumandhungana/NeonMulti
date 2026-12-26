//! High-level intermediate representation (HIR).
//!
//! HIR is the typed, name-resolved form that sits between a frontend's AST and
//! NIR. This crate currently only reserves that position in the workspace: its
//! data structures will be designed with the first frontend, which is their
//! first consumer.
