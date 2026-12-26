# NeonMulti: Runtime

## NeonMulti Runtime

The runtime is an independent subsystem responsible for application execution.

### Runtime modules

- Runtime Core
- Memory Manager
- Garbage Collector
- Object Runtime
- Task Scheduler
- Synchronization
- Exception Engine
- Native I/O
- Networking
- Foreign Function Interface
- Telemetry and Monitoring
- Platform Abstraction

### Runtime Philosophy

The runtime should provide common execution services while allowing language-specific semantic adapters.

For example:

- Java adapter: Java object and exception semantics.
- Go adapter: Goroutine and channel semantics.
- Rust adapter: Ownership and borrowing semantics.
- Python adapter: Dynamic object semantics.
- JavaScript adapter: ECMAScript object and asynchronous execution semantics.

A shared scheduler does not mean that all languages must have identical concurrency behavior.
