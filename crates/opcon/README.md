# OpCon (`opcon`)

OpCon generates interface contracts from one tarpc service declaration.
It validates public arguments and prepares typed requests without starting a service.
Your application owns transport, scheduling, and authorization.

## Dependencies and versions

With Rust 1.93 or later, run these commands in the consuming package:

```sh
cargo add opcon@0.3
cargo add 'schemars@=1.2.3' 'ts-rs@=12.0.1'
cargo add serde@1 --features derive
cargo add serde_json --features arbitrary_precision
cargo add 'tarpc@=0.38.0' --no-default-features --features serde1
```

The in-process example below also uses `cargo add futures@0.3` to run its handler.
If you manage dependencies in a workspace, use these manifest entries instead:

```toml
[dependencies]
opcon = "0.3"
schemars = "=1.2.3"
serde = { version = "1", features = ["derive"] }
serde_json = { version = "1", features = ["arbitrary_precision"] }
tarpc = { version = "=0.38.0", default-features = false, features = ["serde1"] }
ts-rs = "=12.0.1"
futures = "0.3" # Used by the in-process example below.
```

The service macro delegates service generation and dispatch to tarpc 0.38.0.
It derives Schemars 1.2.3 and ts-rs 12.0.1 on tarpc's actual request and response enums.
Consumers need direct dependencies named `tarpc`, `serde`, `schemars`, and `ts-rs`.
These upstream macros use their conventional crate names in generated code.
Enable tarpc's `serde1` feature and Serde's `derive` feature.
The attribute accepts `crate = path` when the companion crate has another name.
It also accepts `derive = [Path, ...]` for additional envelope derives.

The companion pins its generator versions.
Generator updates require regeneration and consumer checks.
The manifest version is `CONTRACT_VERSION`.
Fingerprints also cover canonical schemas, projected schemas, and exposure policies.
A fingerprint change does not grant runtime authority.
Clients must reject a version or fingerprint mismatch before a mutation.

## Optional Clap adapter

Default features are empty. Default builds do not depend on Clap.
Enable `clap` only when you need generated CLI commands:

```toml
opcon = { version = "0.3", features = ["clap"] }
clap = "4.5"
```

With Cargo, run `cargo add opcon@0.3 --features clap` and `cargo add clap@4.5`.
The adapter lives at `opcon::clap`.
The [Clap module guide](https://docs.rs/opcon/0.3.0/opcon/clap/) describes argument shapes, presentation metadata, JSON files, and parsing limits.
The [queue tutorial](https://github.com/reyamira/operation-contract/blob/v0.3.0/crates/opcon/examples/queue.rs) shows local tarpc dispatch and MCP metadata.

From this checkout, run:

```sh
cargo run -p opcon --features clap --example queue -- jobs enqueue --title report
```

### Migrating from 0.2 to 0.3

Replace the `operation-contract` dependency with `opcon = "0.3"`.
Keep any enabled features, including `clap`.
Replace `operation_contract` imports and attribute paths with `opcon`, including `#[opcon::service]` and `opcon::clap`.
If you use the macro implementation crate directly, replace `operation-contract-macros` with `opcon-macros`.
Prefer the core crate's `service` re-export instead.
Update package selectors from `-p operation-contract` to `-p opcon`.
Update checkout paths from `crates/operation-contract` to `crates/opcon`.
The matching macro directory becomes `crates/opcon-macros`.

The Cargo package version changes to `0.3.0`. The wire format does not change.
`CONTRACT_VERSION` remains `1`. Keep checking the manifest version and fingerprint before mutations.
The [published 0.2.0 documentation](https://docs.rs/operation-contract/0.2.0/operation_contract/)
still describes `operation-contract`, not the renamed source checkout.

### Migrating from 0.1

Version 0.2 moved the separate `operation-contract-clap` adapter into the core crate's optional `clap` feature.
For the current checkout, remove `operation-contract-clap` and enable `opcon`'s `clap` feature as shown above.
Replace `operation_contract_clap::{Cli, Error, Invocation}` imports with `opcon::clap::{Cli, Error, Invocation}`.
Keep your direct `clap` dependency if you use Clap types.
The adapter API and behavior did not change when it moved.

The macro crate remains separate and pinned to the core version.
Use its re-export, `#[opcon::service]`.
Published 0.1 crates remain available on crates.io.
Neither the 0.2 workspace nor the current workspace includes a separate adapter crate or compatibility shim.

## Independent consumer

This example uses the generated handler trait and tarpc's actual `Serve` implementation.
The private `scope` field never becomes a public argument.
The local state changes only after argument preparation succeeds.

```rust
use std::cell::Cell;
use opcon::{ContractError, Exposure, JsonValue, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tarpc::server::Serve;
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
```

Every method takes one `request` DTO and returns `Result<T, E>`.
All methods share the error type.
Typed successful results require `E: From<ContractError>` for serialization errors.
`JsonValue` successful results move directly from their real response variants.
They do not pass through another serialization step.
Use the companion's `JsonValue` name for this transparent open-contract wrapper.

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

Generated `<Service>Contract` methods include:

- `try_registry()` and `registry()` return the cached registry.
- `prepare(surface, tool, arguments)` returns the actual tarpc request enum.
- `decode(PreparedCall)` validates and decodes a canonical prepared call.
- `into_result(response)` unwraps actual tarpc response variants.
- `typescript()` returns wire DTO declarations without file I/O.
- `javascript_metadata()` returns version, fingerprint, and projected operations.

`Registry::tools(surface)` returns grouped MCP-shaped definitions.
`Registry::operations(surface)` returns individual public action metadata.
`Registry::fingerprint(surface)` reads the cached digest.
`Registry::javascript_metadata(surface)` also includes full schemas.
For a small binding handshake, use `CONTRACT_VERSION` and `fingerprint` directly.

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
