# 1. Record architecture decisions

Status: Accepted
Date: 2026-12-26

## Context

NeonMulti is planned to grow over years and languages. Code shows what was built, but
not why, nor which alternatives were rejected.

## Decision

Decisions that are expensive to reverse are recorded in `docs/adr`, one file each,
numbered in order. Rules for NIR in detail stay in `docs/nir.md`.

## Consequences

A change that contradicts an accepted ADR needs a new ADR first.
