# operation-contract

Define an operation once in Rust. Give a CLI, an MCP tool, and a TypeScript
client different ways to call it without maintaining three sets of validation rules.

For example, a job queue can accept a title from a caller while the application
chooses the queue. One rule controls both the CLI flags and the MCP input schema:

```rust
[Surface::Mcp, Surface::Cli].map(|surface| {
    Exposure::new(surface, "jobs")
        .action("enqueue")
        .fixed("queue", json!("tutorial"))
})
```

This workspace contains two Rust crates:

| Crate | Responsibility |
| --- | --- |
| [`operation-contract`](crates/operation-contract) | Exposure rules, offline validation, TypeScript generation, and the optional `clap` adapter. |
| [`operation-contract-macros`](crates/operation-contract-macros) | The service attribute that generates real tarpc request and response types plus a contract. |

Use `#[operation_contract::service]` through the core crate's macro re-export.
The crates generate contracts and typed requests.
They do not start an MCP server, choose a transport, or schedule RPC calls.

The core crate has no default features.
Enable its `clap` feature to use `operation_contract::clap`.
Normal default builds do not depend on Clap.

## Try a complete example

The [queue tutorial](crates/operation-contract/examples/queue.rs) declares one
`enqueue` operation and exposes it as the `jobs` tool on MCP and CLI surfaces.
Its request contains `title` and `queue`, but the public caller supplies only `title`.
The application fixes `queue` to `"tutorial"`.

From this checkout, with Rust 1.93 or later, run:

```sh
cargo run -q -p operation-contract --features clap --example queue -- jobs enqueue --title "Write release notes"
```

Expected standard output:

```json
{"position":1,"queue":"tutorial"}
```

The example stores the job in memory and exits.
Each invocation creates a new queue, so its first position is always `1`.
It dispatches through tarpc's generated local `Serve` implementation, without a
socket, server process, or MCP runtime.

To inspect the agent-facing MCP tool definitions without dispatching, run:

```sh
cargo run -q -p operation-contract --features clap --example queue -- --mcp-schema
```

The printed JSON array contains a tool named `jobs` and its generated `inputSchema`.
An agent supplies these arguments to that tool:

```json
{"action":"enqueue","title":"Write release notes"}
```

`action` selects the grouped operation; it is not part of the Rust request DTO.
The schema lists only `action` and `title` as inputs and explicitly rejects `queue`.
An MCP adapter can prepare these arguments with
`JobQueueContract::prepare(Surface::Mcp, "jobs", arguments)`.
The tutorial prints the metadata; it does not implement that adapter or an MCP server.

A caller cannot override the fixed field:

```sh
cargo run -q -p operation-contract --features clap --example queue -- jobs enqueue --title report --queue elsewhere
```

Clap rejects `--queue` with exit status `2`, before dispatch.
An explicit `queue` field in MCP arguments also fails contract preparation,
even when its value matches the fixed value.

### What happens during a call

1. `#[operation_contract::service]` generates the tarpc service and `JobQueueContract`.
2. The exposure provider selects public surfaces, tool names, actions, and fixed fields.
3. `Cli::new(registry)` builds commands from `Surface::Cli`; `Cli::parse` reads the root matches.
4. `JobQueueContract::prepare` validates public arguments, inserts fixed values, and validates the complete canonical request.
5. The application dispatches the generated request through local tarpc `Serve` and unwraps the response with `into_result`.

The example derives a typed response schema as well as its request schema.
It does not maintain separate handwritten CLI arguments or MCP input schemas.

## Use the crates in an application

For the `0.2` release line, the queue example uses these dependencies:

```toml
[dependencies]
operation-contract = { version = "0.2", features = ["clap"] }
clap = "4.5"
futures = "0.3"
schemars = "=1.2.3"
serde = { version = "1", features = ["derive"] }
serde_json = { version = "1", features = ["arbitrary_precision"] }
tarpc = { version = "=0.38.0", default-features = false, features = ["serde1"] }
ts-rs = { version = "=12.0.1", features = ["serde-json-impl"] }
```

For local development, use
`operation-contract = { path = "../operation-contract/crates/operation-contract", features = ["clap"] }`
from a sibling checkout.
The service macros require direct dependencies named `tarpc`, `serde`, `schemars`,
and `ts-rs`, even though the core crate also depends on them.
Keep their generator versions aligned with the core crate.
The tutorial uses `futures` only to execute the local dispatch future.
Omit the `clap` feature and direct Clap dependency when your application needs no CLI.

### Migrating from 0.1

Remove `operation-contract-clap` from your dependencies.
Upgrade `operation-contract` to `0.2` and enable its `clap` feature.
Replace `operation_contract_clap::{Cli, Error, Invocation}` with
`operation_contract::clap::{Cli, Error, Invocation}`.
Keep a direct `clap` dependency when you use Clap's builders or errors.
The adapter API and parsing behavior remain unchanged.

The macro crate stays separate, with its core re-export intact.
Continue using `#[operation_contract::service]`.
The separate adapter crate has no 0.2 workspace package or compatibility shim.
The published 0.1 crates remain available on crates.io for existing consumers.

## Projection is not authorization

An exposure defines what an interface shows and how public arguments map to a
canonical request.
Fixed fields, field selection, renames, and defaults shape that contract.
They do not identify a caller or grant permission to run an operation.

The tutorial trusts its local caller.
A real application must authenticate callers and enforce authorization before dispatch.
Use the canonical operation identity, such as `Invocation::operation`, for application policy;
do not treat a projected tool name as permission.
Version and fingerprint checks detect contract mismatches, not caller authority.

Schema validation runs offline, without HTTP or file reference resolution.
The application still owns file access, resource limits, transport, and error presentation.
For JavaScript clients, use a lossless JSON codec when numbers can exceed safe integer precision.

## Further reading

- [Core crate guide](crates/operation-contract/README.md): service declarations, exposure rules, validation, generated APIs, and TypeScript contracts.
- [Clap adapter guide](crates/operation-contract/CLAP.md): supported argument shapes, presentation metadata, JSON files, and parsing limits.
- [Contributing](CONTRIBUTING.md): development and contribution guidance.

## License

Choose either the [MIT license](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE).
