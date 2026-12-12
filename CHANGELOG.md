# Changelog

## 0.3.0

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
See the [dependency guide](crates/opcon/README.md#dependencies-and-versions) for versions and features.
For workspace commands, use `-p opcon` and `--features opcon/clap` instead of the old package name.

The repository remains [reyamira/operation-contract](https://github.com/reyamira/operation-contract).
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
See the [0.2.0 core dependency guide](https://github.com/reyamira/operation-contract/blob/v0.2.0/crates/operation-contract/README.md#dependencies-and-versions) for generator versions and features.

For workspace scripts, remove references to the old adapter package.
Run its tests through the core package with `--features clap`.
Publish only the macro and core packages, in that order; see the [release procedure](CONTRIBUTING.md#preparing-a-release).
The published 0.1 packages remain available on crates.io.

See the [0.2.0 Clap guide](https://github.com/reyamira/operation-contract/blob/v0.2.0/crates/operation-contract/CLAP.md) and [queue example](https://github.com/reyamira/operation-contract/blob/v0.2.0/crates/operation-contract/examples/queue.rs) for that release's usage.

## 0.1.0 (released)

Initial publication of the core, service macro, and separate Clap adapter crates.
See the [v0.1.0 tag](https://github.com/reyamira/operation-contract/tree/v0.1.0).
