# operation-contract-macros

This procedural macro generates a tarpc service and its operation registry from the same Rust trait.
Use `#[operation_contract::service]` from the [core crate](https://docs.rs/operation-contract/) rather than adding this implementation crate directly.

Each method takes one `request` argument and returns `Result<T, E>`.
The generated contract prepares typed requests, exposes schemas, and emits TypeScript declarations.
The application supplies the handler and decides whether the caller may run it.

The core crate pins the matching macro version. See the [service example](https://docs.rs/operation-contract/#independent-consumer) for a complete local call.
