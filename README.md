<h1 align="center"><img src="docs/assets/header.svg" width="100%" alt="Operation Contract — Define once. Expose everywhere."></h1>

<p align="center">
  <a href="https://crates.io/crates/operation-contract"><img alt="crates.io" src="https://img.shields.io/crates/v/operation-contract?label=crates.io&amp;color=c55220"></a>
  <a href="https://docs.rs/operation-contract/"><img alt="API documentation" src="https://docs.rs/operation-contract/badge.svg"></a>
  <a href="https://github.com/reyamira/operation-contract/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/reyamira/operation-contract/actions/workflows/ci.yml/badge.svg?branch=main"></a>
</p>

**Operation Contract is a Rust library for keeping a CLI, MCP tools, and TypeScript clients in sync.** Declare an operation once. Choose what each interface exposes. Validate calls against the same Rust request before dispatch.

[Install](#install) · [Integrate one operation](docs/integrate.md) · [Queue quickstart](docs/queue.md) · [API reference](https://docs.rs/operation-contract/) · [For coding agents](#for-coding-agents) · [Upgrade from 0.1](CHANGELOG.md#migrate-from-01)

## Install

Operation Contract is a library, not a binary. With Rust 1.93 or later, run these commands in the package that declares your service. No repository checkout required.

```sh
cargo add operation-contract@0.2 'schemars@=1.2.3' 'ts-rs@=12.0.1'
cargo add serde@1 --features derive
cargo add serde_json --features arbitrary_precision
cargo add 'tarpc@=0.38.0' --no-default-features --features serde1
```

The core crate re-exports `#[operation_contract::service]`. Its generated code uses the other crates directly. If your workspace already manages these dependencies, [check versions and features](crates/operation-contract/README.md#dependencies-and-versions) before changing them.

**Optional CLI:** To generate Clap commands and attach them to your own command, also run:

```sh
cargo add operation-contract@0.2 --features clap
cargo add clap@4.5
```

**Next:** [Run a contract test in your project](docs/integrate.md#prove-the-mapping). It needs no server or CLI feature.

## Try it in a checkout

If you cloned this repository, run the [queue example](crates/operation-contract/examples/queue.rs) from its root. No server or credentials required.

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

## For coding agents

Look for the same operation defined in a Rust handler, a command parser, a tool schema, or a client type. If those definitions keep drifting, start with one operation. A single-interface app with no duplicated rules may not need this library.

Follow the [integration guide](docs/integrate.md) to migrate one operation at a time.

1. Record the names, arguments, defaults, and results existing callers expect.
2. Replace duplicate schemas and field mappings. Keep the handlers, transport, and permission checks.
3. **Declare exposure explicitly.** Without a provider, the macro exposes operations to Rust, REPL, MCP, and JavaScript. CLI exposure is opt-in.
4. Test a valid call and a rejected override on each interface. Confirm that rejected calls never reach the handler.
5. Regenerate public client types and check them in CI. Remove the old definitions once the same callers pass.

[Contributing](CONTRIBUTING.md) · [Release notes](CHANGELOG.md) · Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
