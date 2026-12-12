# OpCon macros (`opcon-macros`)

This procedural macro generates a tarpc service and its operation registry from the same Rust trait.
Use `#[opcon::service]` from the [core crate](https://docs.rs/opcon/) rather than adding this implementation crate directly.

Each method takes one `request` argument and returns `Result<T, E>`.
The generated contract prepares typed requests, exposes schemas, and emits TypeScript declarations.
The application supplies the handler and decides whether the caller may run it.

The core crate pins the matching macro version.
See the [service example](https://docs.rs/opcon/0.3.0/opcon/#independent-consumer) for a complete local call and its dependencies.

## Versions and migration

For OpCon 0.3, start with `cargo add opcon@0.3` and the [service macro dependencies](https://docs.rs/opcon/0.3.0/opcon/#dependencies-and-versions).
The published 0.2.0 crates remain `operation-contract` and `operation-contract-macros`.
Their [published documentation](https://docs.rs/operation-contract-macros/0.2.0/operation_contract_macros/) describes the previous names.

For 0.2 to 0.3, replace `#[operation_contract::service]` with `#[opcon::service]`.
Replace other `operation_contract` imports with `opcon`.
If you depend directly on `operation-contract-macros`, replace it with the matching `opcon-macros` version.
Its checkout directory is `crates/opcon-macros`.
Prefer the core re-export so the macro and core versions stay matched.

For 0.1 consumers, the macro remains separate.
The separate Clap adapter moved into the core crate in 0.2.
See the [core migration guide](https://docs.rs/opcon/0.3.0/opcon/#migrating-from-01) before updating adapter imports.
