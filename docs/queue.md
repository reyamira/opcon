# Queue quickstart

Adding the library to an existing service? Start with [the integration guide](integrate.md).
This tutorial runs from the Operation Contract checkout.

The [queue example](../crates/operation-contract/examples/queue.rs) declares one
`enqueue` operation and exposes it as the `jobs` tool on MCP and CLI surfaces.
Its Rust request contains `title` and `queue`, but the public caller supplies only `title`.
The application fixes `queue` to `"tutorial"` for both surfaces:

```rust
fn exposures(_: &str, _: &Value) -> Vec<Exposure> {
    [Surface::Mcp, Surface::Cli]
        .into_iter()
        .map(|surface| {
            Exposure::new(surface, "jobs")
                .action("enqueue")
                .fixed("queue", json!("tutorial"))
        })
        .collect()
}
```

The example derives request and typed response schemas.
It does not maintain separate handwritten CLI arguments or MCP input schemas.

## Run the CLI

From the repository root, with Rust 1.93 or later, run:

```sh
cargo run -q -p operation-contract \
  --features clap --example queue -- \
  jobs enqueue --title "Write release notes"
```

Expected standard output:

```json
{"position":1,"queue":"tutorial"}
```

The example stores the job in memory and exits.
Each invocation creates a new queue, so its first position is always `1`.
It dispatches through tarpc's generated local `Serve` implementation.
It starts no socket, server process, or MCP runtime.

## Inspect the MCP tool

To print the agent-facing tool definitions without dispatching, run:

```sh
cargo run -q -p operation-contract \
  --features clap --example queue -- --mcp-schema
```

The JSON array contains a tool named `jobs` and its generated `inputSchema`.
An agent supplies these arguments to that tool:

```json
{"action":"enqueue","title":"Write release notes"}
```

`action` selects the grouped operation; it is not part of the Rust request DTO.
The schema lists only `action` and `title` as inputs and explicitly rejects `queue`.
An MCP adapter can prepare those arguments with
`JobQueueContract::prepare(Surface::Mcp, "jobs", arguments)`.
The example prints the metadata; it does not implement that adapter or an MCP server.

## Try a rejected override

A caller cannot override the fixed field:

```sh
cargo run -q -p operation-contract \
  --features clap --example queue -- \
  jobs enqueue --title report --queue elsewhere
```

Clap rejects `--queue` with exit status `2`, before dispatch.
An explicit `queue` field in MCP arguments also fails contract preparation,
even when its value matches `"tutorial"`.

## Follow the local dispatch

1. `#[operation_contract::service]` generates the tarpc service and `JobQueueContract`.
2. The exposure provider selects public surfaces, tool names, actions, and fixed fields.
3. `Cli::new(registry)` builds commands from `Surface::Cli`; `Cli::parse` reads the root matches.
4. `JobQueueContract::prepare` validates public arguments, inserts fixed values, and validates the complete canonical request.
5. The application dispatches the generated request through local tarpc `Serve` and unwraps the response with `into_result`.

The crates generate contracts and typed requests.
Your application chooses transport and schedules calls.
See the [core guide](../crates/operation-contract/README.md) for service declarations, exposure rules, validation, generated APIs, and TypeScript contracts.

## Use the example in an application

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

For local development from a sibling checkout, replace the `operation-contract` dependency with:

```toml
operation-contract = { path = "../operation-contract/crates/operation-contract", features = ["clap"] }
```

Use `#[operation_contract::service]` through the core crate's macro re-export.
The service macros require direct dependencies named `tarpc`, `serde`, `schemars`, and `ts-rs`.
Keep their generator versions aligned with the core crate, even though it also depends on them.
The example uses `futures` only to execute the local dispatch future.

The core crate has no default features.
Enable `clap` to use `operation_contract::clap`.
If your application needs no CLI, omit that feature and the direct Clap dependency.
Default builds do not depend on Clap.

See the [core guide's migration section](../crates/operation-contract/README.md#migrating-from-01) for the `0.1` to `0.2` migration.
See the [Clap adapter guide](../crates/operation-contract/CLAP.md) for supported arguments, presentation metadata, JSON files, and parsing limits.

## Projection is not authorization

An exposure defines what an interface shows and how public arguments map to a canonical request.
Fixed fields, field selection, renames, and defaults shape that contract.
They do not identify a caller or grant permission to run an operation.

The example trusts its local caller.
A real application must authenticate callers and enforce authorization before dispatch.
Use the canonical operation identity, such as `Invocation::operation`, for application policy.
Do not treat a projected tool name as permission.
Version and fingerprint checks detect contract mismatches, not caller authority.

Schema validation runs offline, without HTTP or file reference resolution.
The application still owns file access, resource limits, transport, and error presentation.
For JavaScript clients, use a lossless JSON codec when numbers can exceed safe integer precision.
