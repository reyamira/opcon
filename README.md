<h1 align="center"><img src="docs/assets/header.svg" width="100%" alt="OpCon — Define once. Expose everywhere."></h1>

<p align="center">
  <a href="https://crates.io/crates/opcon"><img alt="OpCon on crates.io" src="https://img.shields.io/crates/v/opcon?label=crates.io&amp;color=c55220"></a>
  <a href="https://docs.rs/opcon/"><img alt="API documentation" src="https://docs.rs/opcon/badge.svg"></a>
  <a href="https://github.com/reyamira/opcon/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/reyamira/opcon/actions/workflows/ci.yml/badge.svg?branch=main"></a>
</p>

**OpCon generates typed Rust operations, CLI commands, and MCP tools from one contract.** Use synchronous or asynchronous handlers with your own transport. Add tarpc or TypeScript only when you need them.

[Install](#install) · [Integrate one operation](docs/integrate.md) · [Queue quickstart](docs/queue.md) · [API guide](crates/opcon/README.md) · [For coding agents](#for-coding-agents) · [Migration notes](CHANGELOG.md)

## Install

**Upgrading from 0.4?** [Replace `javascript_metadata()` with `manifest(surface)`](CHANGELOG.md#upgrade-from-04).

With Rust 1.93 or later, install the Rust-only contract in the package that declares your service:

```sh
cargo add opcon@0.5
cargo add 'schemars@=1.2.3'
cargo add serde@1 --features derive
cargo add serde_json --features arbitrary_precision
```

Plain `fn` declarations generate synchronous dispatch without tarpc, ts-rs, or an async runtime.
The [API guide](crates/opcon/README.md#synchronous-dispatch) includes a complete example.

In this checkout, [embedded tools](crates/opcon/README.md#embedded-tools) let an agent, script, or command palette borrow a surface's tools and prepare calls without a server.

| Optional feature | Adds | Installation |
| --- | --- | --- |
| `clap` | Generated CLI commands | `cargo add opcon@0.5 --features clap` |
| `rmcp` | MCP tool routes | `cargo add opcon@0.5 --features rmcp` |
| `tarpc` | RPC clients and servers for all-async services | `cargo add opcon@0.5 --features tarpc` |
| `typescript` | TypeScript bindings | `cargo add opcon@0.5 --features typescript` |

Combine features as needed. Add `clap@4.5` if your code uses Clap types.
For TypeScript, add `ts-rs@=12.0.1` and derive `TS` on your data types.
See [dependency details](crates/opcon/README.md#dependencies-and-versions) for workspace settings and per-service options.

**Next:** [Run a contract test in your project](docs/integrate.md#prove-the-mapping). It needs no server or optional feature.

## Try it in a checkout

Run the [queue example](crates/opcon/examples/queue.rs) from the root of this repository. No server or credentials required.

```sh
cargo run -q -p opcon \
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
#[opcon::service(typescript = false)]
trait JobQueue {
    /// Add a job to the local queue.
    #[operation(exposures = exposures)]
    fn enqueue(request: Enqueue) -> Result<Enqueued, Failure>;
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

Interfaces can use different names, defaults, and fields.
`prepare` validates public arguments, applies those rules, and validates the complete canonical request.
It returns OpCon's typed request enum, independent of RPC.

**Your application owns execution.** OpCon does not start an MCP server, choose a transport, or authorize callers.
The optional [rmcp adapter](crates/opcon/RMCP.md) supplies tool routes for an rmcp server that your application runs.
Check permissions for the canonical operation and resource before dispatch.
Exposure names, fixed fields, and fingerprints do not grant authority.

Plain `fn` declarations generate [synchronous dispatch](crates/opcon/README.md#synchronous-dispatch).
Async and mixed declarations generate local async dispatch.
With `tarpc` enabled, all-async declarations also retain tarpc services and clients.

### In practice: Terma

Terma lets agents operate live terminals and developers test terminal apps. Its MCP tool `wait_for_text` takes a session name. Its test driver calls `waitForText` with a private `sessionId` in the request envelope. Both use the same text and timeout parameters.

Terma keeps its existing positional CLI syntax. It generates TypeScript bindings for named sessions and the test driver, then checks them in CI.

## For coding agents

Look for the same operation defined in a Rust handler, a command parser, a tool schema, or a client type. If those definitions keep drifting, start with one operation. A single-interface app with no duplicated rules may not need this library.

Follow the [integration guide](docs/integrate.md) to migrate one operation at a time.

1. Record the names, arguments, defaults, and results existing callers expect.
2. Replace duplicate schemas and field mappings. Keep the handlers, transport, and permission checks.
3. **Declare exposure explicitly.** Without a provider, the macro exposes operations to Rust, REPL, MCP, and JavaScript. CLI exposure is opt-in.
4. Test a valid call and a rejected override on each interface. Confirm that rejected calls never reach the handler.
5. Regenerate public client types and check them in CI. Remove the old definitions once the same callers pass.

[Contributing](CONTRIBUTING.md) · [Release notes](CHANGELOG.md) · Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
