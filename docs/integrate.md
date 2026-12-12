# Integrate one operation

Use this guide when two interfaces describe the same Rust operation independently. Start with one real caller on each interface. Keep the current handlers and public syntax. If you only need a CLI parser, use Clap directly.

For a `0.1` project that already uses Operation Contract, see [the 0.2 migration](../CHANGELOG.md#migrate-from-01) instead.

## Choose the boundary

Suppose the CLI accepts `jobs enqueue --title report`, but an existing MCP client calls `add_job` with `{"summary":"report"}`. The handler needs `title` and `queue`. The application always selects the `tutorial` queue.

The names differ on purpose. The duplicated rule is **who can choose the queue**. Record one successful request and result from each interface before you change either adapter. Use synthetic data.

| Replace for this operation | Keep in the application |
| --- | --- |
| Separate request schemas and field mappings | Rust request and response types, handler, business rules |
| Handwritten MCP tool definitions and argument conversion | MCP server, transport, identity, authorization, cancellation |
| Repeated CLI flags that the [Clap adapter](../crates/operation-contract/CLAP.md#supported-shapes-and-limits) supports | Root command, positional arguments, short flags, file access policy |
| Handwritten TypeScript copies of public request types | Client methods, connection state, serialization and error handling |

## Prove the mapping

Run the [install commands](../README.md#install) in the package that owns the service. For a workspace, run them from the member directory or select the member with `-p`. Keep existing workspace dependency settings when they meet the [version requirements](../crates/operation-contract/README.md#dependencies-and-versions).

Save this example as `tests/job_contract.rs` in that package. It tests the arguments **after** CLI parsing. It does not need the `clap` feature, an MCP client, or a running service.

```rust
use operation_contract::{ContractError, Exposure, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
#[serde(deny_unknown_fields)]
struct Job {
    #[schemars(length(min = 1))]
    title: String,
    queue: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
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

#[operation_contract::service]
trait Jobs {
    #[operation(exposures = public)]
    async fn enqueue(request: Job) -> Result<u32, Failure>;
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

Both calls must produce `JobsRequest::Enqueue`. Both must reject an explicit `queue`, even when the value matches the application’s choice. This test stops at preparation. It does not prove that your handler enforces permissions.

## Connect the real adapters

1. **Move the declaration into the service module.** Reuse the application's request, success, and error types. Keep one argument named `request` and a common error type across methods. If the trait already uses `#[tarpc::service]`, replace that attribute with `#[operation_contract::service]`. Do not stack them. Import the resulting contract into the test instead of keeping a second declaration.
2. **Choose every public interface.** Without an exposure provider, an operation appears on Rust, REPL, MCP, and JavaScript, but not CLI. Return an empty vector for an internal operation. `rename` takes the external name first. `fixed` rejects caller input; `default` fills an omitted field. See [exposure rules](../crates/operation-contract/README.md#providers-and-exposure).
3. **Route discovery and calls together.** Use `JobsContract::registry().tools(Surface::Mcp)` for MCP discovery. Pass the client's public tool name and arguments to `JobsContract::prepare`. For CLI input, keep the current parser or use [generated commands](../crates/operation-contract/CLAP.md#api). Pass the public tool and arguments, not the canonical Rust field names.
4. **Dispatch only after validation and authorization.** Handle preparation errors before side effects. Check the caller's permission for the underlying operation and resource. Route the typed request to the existing handler. Map the response with `JobsContract::into_result` where appropriate. The [queue example](../crates/operation-contract/examples/queue.rs) demonstrates local dispatch, not authentication.
5. **Generate client types if needed.** Use `registry.operations(surface)` for each client interface and `typescript_binding(name, &schema)` for its public schemas. `JobsContract::typescript()` describes the Rust wire types, not the renamed MCP arguments. Keep runtime validation and use a lossless codec for full-width integers. See [generation details](../crates/operation-contract/README.md#validation-and-generation).

## Before removing the old definitions

- Run the original CLI and MCP calls. Compare the result, public names, defaults, and error behavior with the examples you captured.
- Check discovery. Neither interface should offer `queue`, and the MCP tool should still accept `summary`.
- Try an empty title, an explicit queue, and a valid request from an unauthorized caller. Check that none of them reach the handler or change state.
- Regenerate client bindings. Type-check the consuming code and make CI fail when regeneration leaves a diff.
- Delete the replaced schemas and mappings. Keep the adapter tests against the real service declaration. Repeat for the next operation.
