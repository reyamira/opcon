<h1 align="center"><img src="docs/assets/header.svg" width="100%" alt="Operation Contract — Define once. Expose everywhere."></h1>

<p align="center">
  <a href="https://crates.io/crates/operation-contract"><img alt="crates.io" src="https://img.shields.io/crates/v/operation-contract?label=crates.io&amp;color=c55220"></a>
  <a href="https://docs.rs/operation-contract/"><img alt="API documentation" src="https://docs.rs/operation-contract/badge.svg"></a>
  <a href="https://github.com/reyamira/operation-contract/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/reyamira/operation-contract/actions/workflows/ci.yml/badge.svg?branch=main"></a>
</p>

**Operation Contract is a Rust library for keeping a CLI, MCP tools, and TypeScript clients in sync.** Declare an operation once. Choose what each interface exposes. Validate calls against the same Rust request before dispatch.

[Quickstart](docs/queue.md) · [API reference](https://docs.rs/operation-contract/) · [For coding agents](#for-coding-agents) · [Migrating from 0.1](CHANGELOG.md#migrate-from-01)

## Try it in a checkout

With Rust 1.93 or later, run the [queue example](crates/operation-contract/examples/queue.rs). No server or credentials required.

```sh
cargo run -q -p operation-contract \
  --features clap --example queue -- \
  jobs enqueue --title "Write release notes"
```

```json
{"position":1,"queue":"tutorial"}
```

Notice the `queue` in the result. You never supplied it.

## One rule, two callers

**Before:** Your CLI sets the queue internally. An MCP adapter built from the full request exposes `queue` to the caller. Two paths to the same handler now disagree about who chooses the destination.

**After:** Bind `queue` once for both interfaces. The caller supplies a title. The application chooses the queue.

```rust
#[operation_contract::service]
trait JobQueue {
    /// Add a job to the local queue.
    #[operation(exposures = exposures)]
    async fn enqueue(request: Enqueue) -> Result<Enqueued, Failure>;
}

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

The CLI rejects `--queue`. The MCP tool accepts `{"action":"enqueue","title":"Write release notes"}` and rejects an explicit `queue`, even if it matches `"tutorial"`.

[Inspect the generated tool and try an override →](docs/queue.md#inspect-the-mcp-tool)

## What the contract owns

![A Rust service supplies request and result types to the contract registry. Its exposure rules drive Clap commands, MCP tool definitions, and TypeScript types.](docs/assets/architecture.svg)

Interfaces can use different names, defaults, and fields. `prepare` validates public arguments, applies those rules, then checks the complete request against its schema. Validation runs offline and returns a typed tarpc request.

**Your application owns execution.** The library does not start an MCP server, pick a transport, or authorize callers. Check permissions against the underlying operation before dispatch.

### In practice: Terma

Terma lets agents operate live terminals and developers test terminal apps. Its MCP tool `wait_for_text` takes a session name. Its test driver calls `waitForText` with a private `sessionId` in the request envelope. Both use the same text and timeout parameters.

Terma keeps its existing positional CLI syntax. It generates TypeScript bindings for named sessions and the test driver, then checks them in CI.

## Add it to a Rust project

Start with the [dependency block for the service macro](crates/operation-contract/README.md#dependencies-and-versions). The core crate re-exports `#[operation_contract::service]`. Generated code also needs direct dependencies on `tarpc`, `serde`, `schemars`, and `ts-rs`.

- **Building a CLI?** Enable the optional [`clap` feature](crates/operation-contract/CLAP.md). Default builds do not pull in Clap.
- **Building an MCP adapter?** Use [`registry.tools(Surface::Mcp)`](docs/queue.md#inspect-the-mcp-tool) for discovery and `prepare` for calls.
- **Generating TypeScript?** Use [`typescript_binding`](crates/operation-contract/README.md#validation-and-generation) for public schemas. Use `typescript()` for the underlying Rust wire types. Full-width integers require a lossless JSON codec.

## For coding agents

Look for the same operation defined in a Rust handler, a command parser, a tool schema, or a client type. If those definitions keep drifting, start with one operation. A single-interface app with no duplicated rules may not need this library.

1. Find the request, successful result, and existing public call shapes. Preserve the names clients already use.
2. Declare shared fields once. Use [exposure rules](crates/operation-contract/README.md#providers-and-exposure) for intentional differences. Keep credentials and connection state in the adapter.
3. Test one valid call per interface and one rejected override. Verify the rejected call never reaches the handler.
4. Regenerate client types from the public schema. Check them in CI rather than editing generated files.

[Contributing](CONTRIBUTING.md) · [Release notes](CHANGELOG.md) · Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
