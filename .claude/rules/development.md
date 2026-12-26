# Development rules

Before implementing a feature:

1. Understand the existing architecture.
2. Identify affected crates.
3. Check existing interfaces.
4. Define the implementation plan.
5. Implement the smallest correct solution.
6. Add tests.
7. Run workspace validation.
8. Update relevant documentation.

- Do not introduce unrelated refactoring.
- Do not claim a feature is implemented unless it compiles and its tests pass.
- Do not implement full language compatibility prematurely.
- Document architectural decisions as ADRs in `docs/adr`. Ask for approval of ones that are hard to
  reverse.
- Use benchmarks to validate performance decisions.
- Avoid unnecessary dependencies.
