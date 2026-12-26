# NeonMulti: Roadmap

## Development Roadmap

### Phase 1: Compiler Foundation
- Cargo workspace.
- NIR data structures.
- NIR verifier.
- NIR textual representation.
- LLVM integration.
- macOS ARM64 code generation.
- Native linking.

### Phase 2: Runtime Foundation
- Runtime initialization.
- Native allocator.
- Printing.
- Error handling.
- Platform abstraction.
- Object metadata.

### Phase 3: Java Frontend
- Lexer.
- Parser.
- AST.
- Type checker.
- Java HIR.
- HIR-to-NIR lowering.
- Initial Java standard-library compatibility.

### Phase 4: Complete Native Pipeline
- Java-to-NIR.
- NIR optimization.
- LLVM generation.
- Native linking.
- CLI build and run commands.

### Phase 5: Memory Management
- Managed heap.
- Object allocation.
- Stack maps.
- GC root registration.
- Precise garbage collection.

### Phase 6: Runtime Concurrency
- Native threads.
- Lightweight tasks.
- M:N scheduler.
- Synchronization.
- Async I/O.

### Phase 7: Multi-Language Support
- Rust frontend.
- Go frontend.
- Java compatibility expansion.
- Python frontend.
- JavaScript frontend.
- Cross-language execution.

## First Development Objective

The first engineering objective is:

**Compile a manually constructed NIR program into a native macOS ARM64 executable and execute it without an existing language runtime.**

Expected command:

    neon build hello.nir

Expected execution:

    ./hello

Expected output:

    Hello NeonMulti

Once this pipeline works, implement the Java frontend as the first NIR producer.
