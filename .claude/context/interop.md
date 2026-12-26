# NeonMulti: Interoperability

## Cross-Language Interoperability

NeonMulti must allow modules written in different languages to communicate inside one native process.

Initial interoperability design:

- Stable native ABI.
- Shared primitive representations.
- Opaque object handles.
- Explicit string ownership.
- Typed buffer interfaces.
- Error boundaries.
- Callback support.
- Generated language bindings.

Cross-language object sharing must respect each language's memory and lifetime semantics.

The initial interoperability boundary will use a C-compatible ABI.
