# Integrate one operation

Use this guide when interfaces describe the same Rust operation independently.
Start with one real caller on each interface.
Keep the current handlers and public syntax.
If you only need a CLI parser, use Clap directly.

If you use OpCon 0.3 or an older Operation Contract package, read the [migration notes](../CHANGELOG.md) first.

## Choose the boundary

Suppose the CLI accepts `jobs enqueue --title report`, but an existing MCP client calls `add_job` with `{"summary":"report"}`. The handler needs `title` and `queue`. The application always selects the `tutorial` queue.

The names differ on purpose. The duplicated rule is **who can choose the queue**. Record one successful request and result from each interface before you change either adapter. Use synthetic data.

| Replace for this operation | Keep in the application |
| --- | --- |
| Separate request schemas and field mappings | Rust request and response types, handler, business rules |
| Handwritten MCP tool definitions and argument conversion | MCP server, transport, identity, authorization, cancellation |
| Repeated CLI flags that the [Clap adapter](../crates/opcon/CLAP.md#supported-shapes-and-limits) supports | Root command, positional arguments, short flags, file access policy |
| Handwritten TypeScript copies of public request types | Client methods, connection state, serialization and error handling |

## Prove the mapping

Run the [Rust-only install commands](../README.md#install) in the package that owns the service.
For workspaces, select the member package and keep compatible workspace dependency settings.
See the [dependency guide](../crates/opcon/README.md#dependencies-and-versions) for optional RPC, TypeScript, and Clap features.

Save this example as `tests/job_contract.rs`.
It tests arguments **after** CLI parsing.
It needs no optional feature, async runtime, MCP client, or running service.
The service-level TypeScript opt-out also handles Cargo feature unification without adding `TS` derives to these DTOs.

```rust
use opcon::{ContractError, Exposure, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Job {
    #[schemars(length(min = 1))]
    title: String,
    queue: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Failure {
    code: String,
}

impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self {
        Self { code: error.code }
    }
}

fn public(_: &str, _: &Value) -> Vec<Exposure> {
    [
        Exposure::new(Surface::Cli, "jobs").action("enqueue"),
        Exposure::new(Surface::Mcp, "add_job").rename("summary", "title"),
    ]
    .into_iter()
    .map(|rule| rule.fixed("queue", json!("tutorial")))
    .collect()
}

#[opcon::service(typescript = false)]
trait Jobs {
    #[operation(exposures = public)]
    fn enqueue(request: Job) -> Result<u32, Failure>;
}

#[test]
fn callers_keep_their_names_but_cannot_choose_the_queue() {
    for (surface, tool, args) in [
        (Surface::Cli, "jobs", json!({"action":"enqueue", "title":"report"})),
        (Surface::Mcp, "add_job", json!({"summary":"report"})),
    ] {
        let JobsRequest::Enqueue { request } =
            JobsContract::prepare(surface.clone(), tool, args.clone()).unwrap();
        assert_eq!(request.title, "report");
        assert_eq!(request.queue, "tutorial");

        for value in ["tutorial", "elsewhere"] {
            let mut attempted = args.clone();
            attempted["queue"] = json!(value);
            assert!(JobsContract::prepare(surface.clone(), tool, attempted).is_err());
        }
    }
}
```

```sh
cargo test --test job_contract
```

Both calls must produce the same canonical `JobsRequest::Enqueue`.
Both must reject an explicit `queue`, even when its value matches the application's choice.
This test stops at preparation. It does not prove that your handler enforces permissions.

## Connect the real adapters

1. **Move the declaration into the service module.** Reuse the application's DTOs and common error type. Import that contract into the test; remove the duplicate declaration.
2. **Choose dispatch.** Plain `fn` generates `JobsSync` and `dispatch_sync`. Async and mixed methods generate `JobsAsync` and `dispatch_async`. With `tarpc` enabled, all-async services also retain tarpc APIs. Replace `#[tarpc::service]` with `#[opcon::service]`; do not stack them.
3. **Choose every public interface.** Without a provider, operations appear on Rust, REPL, MCP, and JavaScript, but not CLI. Return an empty exposure vector for internal operations. `rename` takes the external name first. `fixed` rejects caller input; `default` fills omitted fields. See [exposure rules](../crates/opcon/README.md#providers-and-exposure).
4. **Route discovery and calls together.** Use `JobsContract::registry().tools(Surface::Mcp)` for MCP discovery. Pass public tool names and arguments to `JobsContract::prepare`. With an rmcp server, the [rmcp adapter](../crates/opcon/RMCP.md) does both and passes each prepared call to your host. Keep your CLI parser or use [generated commands](../crates/opcon/CLAP.md#api).
5. **Validate, authorize, then dispatch.** Handle preparation errors before side effects. Check the caller's permission for the canonical operation and resource. Call `JobsContract::dispatch_sync(&mut handler, request)` for this synchronous example. Use `JobsContract::into_result` when the adapter needs a JSON result.
6. **Generate client types if needed.** Enable `typescript`, remove the service opt-out, and add direct ts-rs with DTO `TS` derives. Use `registry.operations(surface)` and `typescript_binding(name, &schema)` for public schemas. `JobsContract::typescript()` describes canonical wire types, not renamed MCP arguments. Keep runtime validation and a lossless codec for full-width integers.

The request and response enums, schemas, exposure rules, registry, and wire format do not depend on the dispatch backend.
All adapters must use the same canonical operation for authorization.
Tool names, fixed fields, and contract fingerprints do not grant permissions.
Deserializing a request enum directly skips `prepare` and its exposure validation.

## Before removing the old definitions

- Run the original CLI and MCP calls. Compare the result, public names, defaults, and error behavior with the examples you captured.
- Check discovery. Neither interface should offer `queue`, and the MCP tool should still accept `summary`.
- Try an empty title, an explicit queue, and a valid request from an unauthorized caller. Check that none of them reach the handler or change state.
- Regenerate client bindings. Type-check the consuming code and make CI fail when regeneration leaves a diff.
- Delete the replaced schemas and mappings. Keep the adapter tests against the real service declaration. Repeat for the next operation.
