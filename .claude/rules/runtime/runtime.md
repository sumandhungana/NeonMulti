---
paths:
  - "crates/neon-{runtime,memory,gc,scheduler,object,exceptions,platform,stdlib,telemetry,abi}/**"
---

# Runtime rules

- Memory ownership must be explicit.
- Managed references must be GC-aware.
- Runtime APIs must have stable contracts.
- Never treat managed object references as ordinary pointers.
- Runtime errors must not rely on Rust panics.
- Scheduler and GC must be designed for future concurrency.
- All platform operations must have clear boundaries.
- Keep OS-specific functionality behind platform interfaces.
- Runtime crates never depend on compiler crates. What both need goes in
  `neon-abi`.
- A panic must not unwind across the native ABI into compiled code.
