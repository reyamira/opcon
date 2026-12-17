# OpCon macros (`opcon-macros`)

This procedural macro generates operation contracts from one Rust trait. RPC is optional.
Use `#[opcon::service]` from the [core crate](https://docs.rs/opcon/) instead of adding this implementation crate directly.

Each method takes one `request` argument and returns `Result<T, E>`.
Methods share one error type.
The macro owns canonical `<Service>Request` and `<Service>Response` enums, schemas, validation, exposure rules, and the operation registry.
The application supplies handlers, transport, and authorization.

- Plain `fn` declarations generate `<Service>Sync` and `<Service>Contract::dispatch_sync`.
- All-async and mixed declarations generate `<Service>Async` and `dispatch_async`, preserving each method's sync or async form.
- With `tarpc` enabled, all-async declarations also generate tarpc services, stubs, clients, and serve adapters.
- Mixed declarations are local only.
- `#[opcon::service(sync)]` adds an all-sync handler to an async declaration.

The core crate has no default features. `tarpc`, `typescript`, and `clap` are independent and opt-in.
Default Rust-only contracts need neither tarpc nor ts-rs.
For the OpCon 0.3 RPC and TypeScript APIs, enable `features = ["tarpc", "typescript"]` on `opcon`.
Use `#[opcon::service(typescript = false)]` to keep one service's DTOs free of `TS` when Cargo enables TypeScript elsewhere.
Use `tarpc = false` to suppress RPC for one service when Cargo enables tarpc elsewhere.
These service options do not disable dependencies enabled elsewhere.
Generated RPC code uses `opcon::tarpc`; TypeScript-enabled services still need direct ts-rs and DTO `TS` derives.
The generated derives use Serde and Schemars directly.

All backends share the same contract and wire format.
Exposure rules shape public arguments; they do not authenticate callers or authorize dispatch.
The core crate pins the matching macro version.
Start with `cargo add opcon@0.5`. See the [core guide](https://docs.rs/opcon/0.5.0/opcon/) for dependencies, dispatch examples, and migration instructions.
