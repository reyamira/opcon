# Changelog

## Unreleased

- `Registry::iter_tools` and `Registry::tool` borrow tool definitions and their projected operations by surface. `ToolRef::prepare` validates a call against the selected tool without another lookup.

## 0.5.1

- `Registry::validate_output` checks successful JSON payloads against cached operation schemas.
- Generated contracts add `operation_name`, `prepare_authorized`, and `decode_authorized`. The host supplies the policy and keeps its denial error.
- `opcon::conformance` provides portable cross-interface test cases and lossless integer test tokens.
- Existing dispatch, wire formats, fingerprints, and `CONTRACT_VERSION` are unchanged.

## 0.5.0

### rmcp adapter and portable manifests

- The optional `rmcp` feature adds `opcon::rmcp`. `router(registry, surface)` returns rmcp tool routes built from the registry.
- Each routed call is prepared before it reaches the application's `opcon::rmcp::Host`. The host still authorizes, decodes, dispatches, and handles cancellation.
- `opcon::rmcp::reply` encodes results: objects as structured content, strings as text. Errors use the same rule with `isError`.
- Tools carry their `ContractIdentity` in `_meta["io.github.reyamira.opcon/contract"]`. A call that sends a different identity there fails with `contract_mismatch` before the host runs.
- `Registry::manifest(surface)` returns a serializable `Manifest` with version, surface, fingerprint, grouped tools, and operations. `Registry::identity(surface)` returns its `ContractIdentity`.
- `CONTRACT_VERSION` stays at `1`. Fingerprints do not change.

### Upgrade from 0.4

**Breaking change:** `Registry::javascript_metadata(surface)` and the generated `<Service>Contract::javascript_metadata()` are removed.
Use `registry.manifest(surface)` or `<Service>Contract::manifest(Surface::Javascript)`.
The manifest JSON keeps `version`, `fingerprint`, and `operations`, and adds `surface` and `tools`.

## 0.4.0

### Contract framework and optional backends

- OpCon owns canonical `<Service>Request` and `<Service>Response` enums independently of tarpc.
- Plain `fn` declarations generate `<Service>Sync` and `dispatch_sync`, without an async runtime.
- All-async and mixed declarations generate `<Service>Async` and `dispatch_async`, preserving each method's declared sync or async form.
- With `tarpc` enabled, all-async services retain their tarpc service, stub, client, and serve APIs. Mixed declarations are local only.
- `#[opcon::service(sync)]` adds an all-sync handler to an async declaration.
- Default features are empty. `tarpc`, `typescript`, and `clap` are independent and opt-in.
- Default Rust-only contracts need neither tarpc nor ts-rs nor `TS` derives.
- Use `#[opcon::service(typescript = false)]` or `tarpc = false` to suppress a backend per service during Cargo feature unification.
- Generated RPC code uses `opcon::tarpc`. Existing consumers can retain direct tarpc dependencies.
- Schemas, exposure rules, validation, wire format, CLI/MCP metadata, and fingerprints remain shared across backends.

### Upgrade from 0.3

**Breaking change:** OpCon no longer enables RPC or TypeScript automatically.
To keep both APIs, update the dependency and keep your existing handlers and `TS` derives:

```toml
opcon = { version = "0.4", features = ["tarpc", "typescript"] }
```

If you use Clap, include `"clap"` in the list.
For local Rust contracts, use `opcon = "0.4"` and remove unused tarpc and ts-rs dependencies and `TS` derives.
`CONTRACT_VERSION` stays at `1`. Keep checking the fingerprint before mutations.
See the [dependency guide](crates/opcon/README.md#dependencies-and-versions) and [dispatch guide](crates/opcon/README.md#synchronous-dispatch).

## 0.3.0 (released)

### Migrate from Operation Contract

- The project is now OpCon. Packages become `opcon` and `opcon-macros`, under `crates/opcon` and `crates/opcon-macros`.
- Replace `operation_contract` imports with `opcon`, including `operation_contract::clap` → `opcon::clap`.
- Replace `#[operation_contract::service]` with `#[opcon::service]`. The macro name and behavior are unchanged.
- For direct macro dependencies, replace `operation-contract-macros` with `opcon-macros` and `operation_contract_macros` imports with `opcon_macros`.
- Keep the macro package exactly version-matched to the core. Wire IDs and contract fingerprints do not change with this rename.

Replace the old core dependency with:

```toml
[dependencies]
opcon = { version = "0.3", features = ["clap"] }
```

Without a CLI, omit `features = ["clap"]`. Keep the other required dependencies and their exact generator version pins.
See the [0.3.0 dependency guide](https://docs.rs/opcon/0.3.0/opcon/#dependencies-and-versions) for versions and features.
For workspace commands, use `-p opcon` and `--features opcon/clap` instead of the old package name.

The repository is now [reyamira/opcon](https://github.com/reyamira/opcon).
Existing tags and the published 0.1–0.2 packages retain their original names.

## 0.2.0 (released)

### Changes

- The Clap adapter moves from `operation-contract-clap` into `operation-contract` as `operation_contract::clap`.
- The core crate's optional `clap` feature enables the adapter. Default features remain empty, and default builds do not depend on Clap.
- The workspace now contains two packages: `operation-contract` and `operation-contract-macros`. The macro crate remains separate and exactly version-matched to the core.
- The adapter guide, implementation, integration tests, and queue example now live in the core package. The tests and queue example require `clap`.
- The adapter API and parsing behavior remain unchanged. There is no 0.2 compatibility package or re-export at the old import path.

### Migrate from 0.1

Replace these dependencies:

```toml
[dependencies]
operation-contract = "0.1"
operation-contract-clap = "0.1"
```

With:

```toml
[dependencies]
operation-contract = { version = "0.2", features = ["clap"] }
```

Replace:

```rust
use operation_contract_clap::{Cli, Error, Invocation};
```

With:

```rust
use operation_contract::clap::{Cli, Error, Invocation};
```

Keep a direct `clap = "4.5"` dependency if your application uses Clap builders or error types.
Without a CLI, use `operation-contract = "0.2"` without the `clap` feature or a direct Clap dependency.

Continue using `#[operation_contract::service]`; the core still re-exports the macro.
If you depend directly on `operation-contract-macros`, match its version to the core version.
Service declarations still need direct dependencies named `tarpc`, `serde`, `schemars`, and `ts-rs`.
See the [0.2.0 core dependency guide](https://github.com/reyamira/opcon/blob/v0.2.0/crates/operation-contract/README.md#dependencies-and-versions) for generator versions and features.

For workspace scripts, remove references to the old adapter package.
Run its tests through the core package with `--features clap`.
Publish only the macro and core packages, in that order; see the [release procedure](CONTRIBUTING.md#preparing-a-release).
The published 0.1 packages remain available on crates.io.

See the [0.2.0 Clap guide](https://github.com/reyamira/opcon/blob/v0.2.0/crates/operation-contract/CLAP.md) and [queue example](https://github.com/reyamira/opcon/blob/v0.2.0/crates/operation-contract/examples/queue.rs) for that release's usage.

## 0.1.0 (released)

Initial publication of the core, service macro, and separate Clap adapter crates.
See the [v0.1.0 tag](https://github.com/reyamira/opcon/tree/v0.1.0).
