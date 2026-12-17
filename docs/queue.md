# Queue quickstart

Adding the library to an existing service? Start with [the integration guide](integrate.md).
This tutorial runs from the OpCon checkout.

The [queue example](../crates/opcon/examples/queue.rs) declares one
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

The example uses plain DTOs and declares synchronous operations:

```rust
#[opcon::service(typescript = false)]
trait JobQueue {
    #[operation(exposures = exposures)]
    fn enqueue(request: Enqueue) -> Result<Enqueued, Failure>;
}
```

It derives request and typed response schemas.
It maintains no separate CLI arguments or MCP input schemas.
The TypeScript opt-out keeps DTOs free of `TS` derives when Cargo enables TypeScript elsewhere.

## Run the CLI

From the repository root, with Rust 1.93 or later, run:

```sh
cargo run -q -p opcon \
  --features clap --example queue -- \
  jobs enqueue --title "Write release notes"
```

Expected standard output:

```json
{"position":1,"queue":"tutorial"}
```

The example stores the job in memory and exits.
Each invocation creates a new queue, so its first position is always `1`.
It implements `JobQueueSync` and calls `JobQueueContract::dispatch_sync` on the calling thread.
It needs no tarpc, ts-rs, async runtime, socket, server process, or MCP runtime.

## Inspect the MCP tool

To print the agent-facing tool definitions without dispatching, run:

```sh
cargo run -q -p opcon \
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
For an rmcp server, the [rmcp adapter](../crates/opcon/RMCP.md) routes these tools and prepares their arguments.

## Try a rejected override

A caller cannot override the fixed field:

```sh
cargo run -q -p opcon \
  --features clap --example queue -- \
  jobs enqueue --title report --queue elsewhere
```

Clap rejects `--queue` with exit status `2`, before dispatch.
An explicit `queue` field in MCP arguments also fails contract preparation,
even when its value matches `"tutorial"`.

## Follow the local dispatch

1. `#[opcon::service(typescript = false)]` generates canonical request and response enums, `JobQueueSync`, and `JobQueueContract`.
2. The exposure provider selects public surfaces, tool names, actions, and fixed fields.
3. `Cli::new(registry)` builds commands from `Surface::Cli`; `Cli::parse` reads the root matches.
4. `JobQueueContract::prepare` validates public arguments, inserts fixed values, and validates the complete canonical request.
5. The application calls `JobQueueContract::dispatch_sync(&mut handler, request)` and unwraps the response with `into_result`.

The same canonical contract supplies CLI parsing, MCP metadata, validation, wire format, and fingerprints.
Your application chooses transport, scheduling, and authorization.
See the [core guide](../crates/opcon/README.md) for async dispatch, optional tarpc, exposure rules, and TypeScript generation.

## Use the example in an application

To run this example in your own project, use these dependencies:

```toml
[dependencies]
opcon = { version = "0.5", features = ["clap"] }
clap = "4.5"
schemars = "=1.2.3"
serde = { version = "1", features = ["derive"] }
serde_json = { version = "1", features = ["arbitrary_precision"] }
```

Use `#[opcon::service]` through the core crate's macro re-export.
The queue example uses Serde, serde_json, and Schemars directly.
This synchronous example needs neither tarpc nor ts-rs.

The `clap` feature does not enable RPC or TypeScript.
If your application needs no CLI, omit `clap` and the direct Clap dependency.

See the [migration notes](../CHANGELOG.md) for existing Operation Contract projects.
See the [Clap adapter guide](../crates/opcon/CLAP.md) for supported arguments, presentation metadata, JSON files, and parsing limits.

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
