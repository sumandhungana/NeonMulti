# 6. Run on Windows x64 first

Status: Accepted
Date: 2026-12-26

## Context

The project's initial target is macOS on ARM64, but development happens on Windows,
where macOS programs cannot be run or tested.

## Decision

Windows x64 is the first platform on which programs run. macOS remains a target.

## Consequences

- Every feature is tested by running programs from the first day.
- `neon-linker` has settings for macOS and Linux, but nobody has tried them. They must
  not be called supported before tests have run there.
- The compiler produces executables only for the platform it runs on.
