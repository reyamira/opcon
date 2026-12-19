# OpCon (`opcon`)

OpCon generates operation contracts from one Rust trait.
It owns canonical request and response enums, schemas, exposure rules, validation, and interface metadata.
RPC is optional. Your application owns transport, scheduling, and authorization.

## Dependencies and versions

With Rust 1.93 or later, install a Rust-only contract:

```sh
cargo add opcon@0.5
cargo add 'schemars@=1.2.3'
cargo add serde@1 --features derive
cargo add serde_json --features arbitrary_precision
```

The equivalent manifest is:

```toml
[dependencies]
opcon = "0.5"
schemars = "=1.2.3"
serde = { version = "1", features = ["derive"] }
serde_json = { version = "1", features = ["arbitrary_precision"] }
```

Generated derives use `serde` and `schemars` directly. The examples also use `serde_json` for public arguments.
The attribute accepts `crate = path` when the companion crate has another name.
It also accepts `derive = [Path, ...]` for additional envelope derives.

| Feature | Default | Purpose |
| --- | --- | --- |
| `tarpc` | No | RPC services and clients for all-async declarations; re-exports `opcon::tarpc` |
| `typescript` | No | TypeScript derives and generation |
| `clap` | No | Generated CLI commands through `opcon::clap` |
| `rmcp` | No | Tool routes for an rmcp MCP server through `opcon::rmcp` |

Default features are empty. The four features are independent.
Rust-only contracts need neither tarpc nor ts-rs.
Plain and async handlers can dispatch locally without an RPC backend.
See [Upgrading from 0.3](#upgrading-from-03) to keep the previous APIs.

For TypeScript-enabled services, add `ts-rs = "=12.0.1"` and derive `ts_rs::TS` on DTOs.
Use `#[opcon::service(typescript = false)]` to disable TypeScript for one service when Cargo enables it elsewhere.
Its DTOs then need no `TS` derives.
Use `tarpc = false` to suppress RPC for one service when Cargo enables tarpc elsewhere.
These service settings do not disable Cargo dependencies enabled by other services.
They do not change canonical schemas, wire format, exposure rules, or fingerprints.
Generated RPC code uses the tarpc re-export; existing consumers can keep their direct tarpc 0.38.0 dependency.
The [RPC example](#independent-consumer) uses `futures = "0.3"` only to run its local future.

Generator versions are pinned. Generator updates require regeneration and consumer checks.
The manifest version is `CONTRACT_VERSION`.
Fingerprints cover canonical schemas, projected schemas, and exposure policies.
Clients must reject a version or fingerprint mismatch before a mutation.
A fingerprint does not grant runtime authority.

## Optional Clap adapter

Enable `clap` and add a direct Clap dependency when your code uses its types:

```toml
opcon = { version = "0.5", features = ["clap"] }
clap = "4.5"
```

Add `tarpc` and `typescript` to that feature list if you also need those backends.
The adapter lives at `opcon::clap`.
The [Clap module guide](https://docs.rs/opcon/0.5.1/opcon/clap/) describes argument shapes, metadata, JSON files, and parsing limits.
The [queue tutorial](https://github.com/reyamira/opcon/blob/v0.5.1/docs/queue.md) shows synchronous dispatch and MCP metadata:

```sh
cargo run -p opcon --features clap --example queue -- jobs enqueue --title report
```

## Optional rmcp adapter

Enable `rmcp` to serve a registry's tools from an rmcp server:

```toml
opcon = { version = "0.5", features = ["rmcp"] }
rmcp = { version = "3.14", features = ["server", "macros"] }
```

`opcon::rmcp::router` builds the tool routes. The application implements `opcon::rmcp::Host`,
which receives each prepared call with its rmcp request context.
The application still authorizes, decodes, dispatches, and handles cancellation.
The [rmcp module guide](RMCP.md) describes discovery, result encoding, and contract pinning.

## Upgrading from 0.3

To keep both previous backends, use:

```toml
opcon = { version = "0.5", features = ["tarpc", "typescript"] }
```

Keep `"clap"` in the list if your application uses generated CLI commands.
Keep the existing tarpc handlers and `TS` derives for the backends you retain.
For local Rust dispatch, remove unused backends, their direct dependencies, and any unused `TS` derives.

OpCon now generates the request and response enums itself. Their wire format is unchanged.
`CONTRACT_VERSION` remains `1`. Check the version and fingerprint before mutations.

For `operation-contract` 0.1 or 0.2, first follow the [package migration notes](https://github.com/reyamira/opcon/blob/v0.5.1/CHANGELOG.md#migrate-from-operation-contract).

## Independent consumer

This example uses `opcon = { version = "0.5", features = ["tarpc", "typescript"] }`.
It uses the generated tarpc handler trait and `Serve` implementation with OpCon's canonical request and response enums.
The private `scope` field never becomes a public argument.
The local state changes only after argument preparation succeeds.

```rust
# #[cfg(all(feature = "tarpc", feature = "typescript"))]
# {
use std::cell::Cell;
use opcon::{ContractError, Exposure, JsonValue, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use opcon::tarpc::{self, server::Serve};
use ts_rs::TS;

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
#[serde(deny_unknown_fields)]
struct Add { amount: u32, scope: String }

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
struct Failure { code: String }
impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self { Self { code: error.code } }
}

fn public(_: &str, _: &Value) -> Vec<Exposure> {
    vec![Exposure::new(Surface::Javascript, "counter")
        .action("add").fixed("scope", json!("local"))]
}

#[opcon::service]
trait Counter {
    #[operation(exposures = public)]
    async fn add(request: Add) -> Result<JsonValue, Failure>;
}

struct Local(Cell<u64>);
impl Counter for &Local {
    async fn add(self, _: tarpc::context::Context, request: Add)
        -> Result<JsonValue, Failure>
    {
        assert_eq!(request.scope, "local");
        let count = self.0.get() + u64::from(request.amount);
        self.0.set(count);
        Ok(json!({"count": count}).into())
    }
}

let local = Local(Cell::new(0));
let request = CounterContract::prepare(
    Surface::Javascript, "counter", json!({"action":"add", "amount":3}),
).unwrap();
let response = futures::executor::block_on(
    (&local).serve().serve(tarpc::context::current(), request),
).unwrap();
assert_eq!(CounterContract::into_result(response).unwrap()["count"], 3);
assert!(CounterContract::prepare(
    Surface::Javascript, "counter",
    json!({"action":"add", "amount":3, "scope":"local"}),
).is_err());
assert_eq!(local.0.get(), 3);
# }
```

Every method takes one `request` DTO and returns `Result<T, E>`.
All methods share the error type.
Typed successful results require `E: From<ContractError>` for serialization errors.
`JsonValue` successful results move directly from their real response variants.
They do not pass through another serialization step.
Use the companion's `JsonValue` name for this transparent open-contract wrapper.

## Synchronous dispatch

Declare plain `fn` methods to generate `<Service>Sync` and `<Service>Contract::dispatch_sync`.
The dispatcher borrows the handler mutably and returns the canonical response enum.
This complete example works with default features or `default-features = false`, without tarpc, ts-rs, or an async runtime.
The per-service TypeScript opt-out also keeps it valid when another service enables TypeScript through Cargo feature unification.

```rust
use opcon::{ContractError, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Failure { code: String }

impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self { Self { code: error.code } }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Add { amount: u32 }

#[opcon::service(typescript = false)]
trait Counter {
    fn add(request: Add) -> Result<u32, Failure>;
}

struct Local(u32);

impl CounterSync for Local {
    fn add(&mut self, request: Add) -> Result<u32, Failure> {
        self.0 = self.0.checked_add(request.amount)
            .ok_or_else(|| Failure { code: "overflow".into() })?;
        Ok(self.0)
    }
}

let mut local = Local(0);
let max_increment = 5;
let request = CounterContract::prepare_authorized(
    Surface::Rust, "add", json!({"amount": 3}), |request| {
        let CounterRequest::Add { request } = request;
        if request.amount > max_increment {
            return Err("permission_denied");
        }
        Ok(())
    },
).unwrap();
let operation = CounterContract::operation_name(&request);
let response = CounterContract::dispatch_sync(&mut local, request);
assert!(matches!(response, CounterResponse::Add(Ok(3))));
let value = CounterContract::into_result(response).unwrap();
CounterContract::registry().validate_output(operation, &value).unwrap();
```

For a Unix stream, your application defines message framing and encoding.
You can send the typed response directly, including any handler error.
`dispatch_sync` does not validate input or authorize callers.
Deserializing a request enum directly skips the exposure rules and schema checks in `prepare`.
For public calls, run `prepare` on the server and check permissions before dispatch.

## Embedded tools

An application can use the registry directly for a command palette, plugin, script, or agent.
No optional feature or server is required.
Use an explicit `Surface::Named` exposure to keep an internal tool off public interfaces.

```rust
use opcon::{Exposure, JsonValue, Surface};
use serde_json::{Value, json};

fn palette(_: &str, _: &Value) -> Vec<Exposure> {
    vec![Exposure::new(Surface::Named("palette".into()), "view").action("zoom")]
}

#[derive(Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct Zoom { percent: u32 }

#[opcon::service(typescript = false)]
trait Editor {
    /// Set the zoom level.
    #[operation(exposures = palette)]
    fn zoom(request: Zoom) -> Result<JsonValue, String>;
}

struct Window(u32);
impl EditorSync for Window {
    fn zoom(&mut self, request: Zoom) -> Result<JsonValue, String> {
        self.0 = request.percent;
        Ok(json!(self.0).into())
    }
}

let registry = EditorContract::try_registry().unwrap();
let surface = Surface::Named("palette".into());
for tool in registry.iter_tools(&surface) {
    println!("{}: {}", tool.name(), tool.description());
}

let tool = registry.tool(&surface, "view").unwrap();
let call = tool.prepare(json!({"action": "zoom", "percent": 125})).unwrap();
let max_zoom = 200;
let request = EditorContract::decode_authorized(call, |request| {
    let EditorRequest::Zoom { request } = request;
    (request.percent <= max_zoom).then_some(()).ok_or("zoom_limit")
}).unwrap();
let mut window = Window(100);
let response = EditorContract::dispatch_sync(&mut window, request);
assert_eq!(EditorContract::into_result(response).unwrap().0, json!(125));
```

`ToolRef` and `OperationRef` borrow the registry, not the lookup keys.
You can keep a tool handle with the application's callback instead of looking up the name again.
Use `tool.input_schema()` for the complete call, including the `action` selector on grouped tools.
`tool.operations()` yields one projection per action, or one with `action() == None` for a flat tool.
Each projection has its own description, annotations, input schema without the group selector, and successful output schema.

`tool.prepare(arguments)` applies the same exposure rules and validation as `registry.prepare(surface, name, arguments)`.
Use the originating contract to decode the result and apply your application's policy.
Neither the surface nor a read-only hint grants permission to dispatch.

## Async and mixed declarations

All-async and mixed `fn`/`async fn` declarations generate `<Service>Async`.
Each method takes `&mut self` and preserves its declared synchronous or asynchronous form.
Call `<Service>Contract::dispatch_async(&mut handler, request).await` for local dispatch.
OpCon adds no executor; your application runs the future.

With `tarpc` enabled, all-async declarations also generate `<Service>`, `<Service>Stub`, `<Service>Client`, and `Serve<Service>`.
Mixed declarations are local only, even when `tarpc` is enabled.
All-sync declarations use `<Service>Sync`, not a tarpc service.
Use `#[opcon::service(sync)]` on an async declaration to also generate an all-sync `<Service>Sync` and `dispatch_sync`.
All dispatch paths share the same canonical request and response enums, registry, validation, schemas, and exposure rules.
Dispatch does not prepare arguments or authorize callers.

## Authorize decoded requests

For public arguments, use `prepare_authorized(surface, tool, arguments, policy)`.
It applies the same exposure rules and typed decoding as `prepare`.
For a call from the rmcp router, use `decode_authorized(call.prepared, policy)`.
Like `decode`, it checks the canonical operation, variant, and request before decoding.
It cannot prove which surface produced a `PreparedCall`.
Never accept a caller-supplied `PreparedCall` as proof of exposure.

Both methods call `policy(&request)` once after successful decoding.
The closure can borrow caller context and inspect nested arguments.
On success, the method returns the same typed request without dispatching it.
`AuthorizationError::Contract` contains a preparation or decoding error.
`AuthorizationError::Denied` retains the host's error without conversion. Its `Display` implementation hides the denial details.
The host decides what to disclose to callers.

`operation_name(&request)` returns the canonical name, not the tool or action.
If you receive a typed request directly, apply the same host policy before dispatch.
Neither local dispatch nor tarpc automatically runs the policy.

## Providers and exposure

`definition` providers have signature `fn(&str) -> serde_json::Value`.
They return metadata containing an `inputSchema`.
Without a provider, the macro derives the input schema from the request DTO.
Output schemas always derive from the declared successful result type.

`exposures` providers have signature `fn(&str, &Value) -> Vec<Exposure>`.
The macro sets canonical `name` and optional `tool` and `action` metadata first.
Providers can use generic paths, such as `definition = local::<Request>`.
Without an exposure provider, the method appears under its own name on Rust, REPL, MCP, and JavaScript surfaces.
CLI exposure is always explicit.
Applications can use `Surface::Named(String)` for other interfaces.
An empty exposure list excludes the operation from every public surface.

`fixed` binds canonical fields and rejects their explicit external supply.
`rename(external, canonical)` maps a public name to a Rust request field.
`default(field, value)` uses the external name and fills an omitted field only.
An explicit null is not an omission.
`fields` restricts external keys.
Hidden required fields need fixed bindings or explicit defaults.
The public `action` selector belongs to a grouped exposure, not its request DTO.
A flat exposure has no public action selector.

For dynamic operation families, providers can return `actionDefinitions` keyed by canonical fixed action.
Each entry contains its projected `inputSchema` and action metadata.
The full canonical input schema still validates the final request.
Grouped descriptions use `toolDescription`, then `toolDescriptions[tool]`, then the action description.
Public operation metadata retains examples, annotations, admission, and details.
Examples use the same field selection, renames, and fixed values as calls.

## Validation and generation

`Registry::new` rejects invalid definitions before calls can dispatch.
It rejects duplicate operation, variant, and tool/action names, invalid renames, and unbound required fields.
`SchemaValidator::new(&schema)` compiles an independent offline validator.
`validate(&value)` and `is_valid(&value)` reuse that validator.
`for_subschema(&field_schema, &root_schema)` preserves the original document's local references when compiling one field.

Validation uses Draft 2020-12 and jsonschema 0.65.0.
HTTP and file resolver features are disabled.
The validator also uses offline options and rejects external references.
Local references, recursion, tuples, patterns, and canonical cross-field constraints use the schema engine.
Projected schemas describe public structural arguments.
Canonical validation enforces complete constraints after bindings, defaults, and renames.
The immutable registry shares compiled validators for identical schemas.
No call compiles or copies a schema.
Public `ContractError` diagnostics do not include submitted values or raw validator errors.

`registry.validate_output(operation, &value)` checks a successful JSON payload against the cached serialization schema.
Pass the canonical operation name and the unwrapped result, not the transport envelope.
An unknown name or invalid payload returns `invalid_response` without including private data.
`JsonValue` accepts any JSON value.
Handler errors, `into_result`, and `rmcp::reply` do not automatically run this check.
An invalid response does not mean that a mutation failed.

## Cross-interface tests

Use `opcon::conformance::Case` to give different public calls one expected canonical request or failure.
`case.check(registry)` tests preparation and validates any example output without running a handler.
`case.check_with(registry, invoke)` also checks actual successful payloads or the failure stage and code.
The callback receives the public `Call` and the validated `PreparedCall`.
It supplies the application's policy, dispatch, and side-effect checks.
Use `opcon::conformance::INTEGER_TOKENS` to exercise full-width integer codecs in both directions.

For example, this fixture compares a grouped CLI action with a flat MCP tool.
The fixture stores JSON payloads as text so that clients can use their own lossless codec.

```rust
use opcon::{Exposure, Operation, Registry, Surface, conformance::Case};
use serde_json::json;

let registry = Registry::new(vec![Operation::new(
    "enqueue", "Enqueue",
    json!({"name":"enqueue", "inputSchema":{
        "type":"object", "required":["title"], "properties":{"title":{"type":"string"}}
    }}),
    json!({"type":"integer"}),
    vec![
        Exposure::new(Surface::Cli, "jobs").action("enqueue"),
        Exposure::new(Surface::Mcp, "add_job").rename("summary", "title"),
    ],
)]).unwrap();

let case: Case = serde_json::from_value(json!({
    "calls": [
        {"surface":"cli", "tool":"jobs", "arguments":r#"{"action":"enqueue","title":"report"}"#},
        {"surface":"mcp", "tool":"add_job", "arguments":r#"{"summary":"report"}"#}
    ],
    "expected":{"success":{
        "operation":"enqueue", "request":r#"{"title":"report"}"#, "output":"1"
    }}
})).unwrap();
case.check(&registry).unwrap();
```

For rejection cases, use an expectation such as `{"failure":{"stage":"prepare","code":"invalid_arguments"}}`.
Use `check_with` for failures after preparation.

## Generated methods

Generated `<Service>Contract` methods include:

- `try_registry()` and `registry()` return the cached registry.
- `prepare(surface, tool, arguments)` returns the canonical `<Service>Request` enum.
- `decode(PreparedCall)` validates and decodes a canonical prepared call.
- `into_result(response)` unwraps canonical response variants.
- `typescript()` returns wire DTO declarations without file I/O when the feature and service setting enable it.
- `manifest(surface)` returns the portable contract manifest for one surface.

The `typescript` feature also enables `typescript_binding`; Rust-only builds retain schemas and metadata without TypeScript dependencies.
`Registry::tools(surface)` returns grouped MCP-shaped definitions.
`Registry::operations(surface)` returns individual public action metadata.
`Registry::fingerprint(surface)` reads the cached digest.

`Registry::manifest(surface)` returns a `Manifest`: version, surface, fingerprint, grouped tools, and operations.
It serializes to flat JSON. Store it, ship it to clients, or load it without the Rust service.
`Registry::identity(surface)` returns only the `ContractIdentity`: version, surface, and fingerprint.
A stored manifest also deserializes as a `ContractIdentity`.
Clients pin that identity and compare it before mutations. It does not grant authority.

`typescript_binding(name, &schema)` generates projected structural aliases.
It reuses the common `JsonValue` alias from `typescript()`.
It preserves local references, recursive shapes, tuples, and optional fields.
TypeScript cannot enforce patterns or numeric ranges; runtime schemas enforce them.
Full-width integer types use `number | bigint`.
Open `JsonValue` includes that union recursively.
Wire JSON retains number tokens, not numeric strings.
JavaScript clients must use a lossless codec and reject unsafe Number inputs.
Ordinary `JSON.parse` can lose integer precision and is not a compatible decoder.

JavaScript object properties can be `undefined`; the codec omits those properties.
Top-level `undefined` and undefined array elements remain invalid.
