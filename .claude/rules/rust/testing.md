---
paths:
  - "crates/**/*.rs"
---

# Testing rules

- Add unit tests for every compiler stage.
- Keep compiler modules independently testable.
- Test invalid input as well as valid input, and assert the exact error rather
  than just that one occurred.
- Compare printed IR with complete expected text.
- Input from users must never cause a panic, however malformed.
