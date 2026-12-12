# Clap adapter

Build Clap commands from an existing `operation-contract::Registry` and its
`Surface::Cli` projections. The application retains ownership of file access and execution.

This module requires the core crate's optional `clap` feature.
Default builds do not enable it or depend on Clap.

## Dependencies

```toml
[dependencies]
operation-contract = { version = "0.2", features = ["clap"] }
clap = "4.5"
```

If you also declare a service, include the [service macro dependencies](https://docs.rs/operation-contract/#dependencies-and-versions).

## API

```rust,ignore
Cli::new(&Registry) -> Result<Cli, Error>
Cli::from_metadata(operations: Value, tools: Value) -> Result<Cli, Error>
Cli::commands(&self) -> Vec<clap::Command>
Cli::contains_tool(&self, &str) -> bool
Cli::parse(&self, &clap::ArgMatches) -> Result<Invocation, clap::Error>

pub struct Invocation {
    pub operation: String,
    pub tool: String,
    pub arguments: serde_json::Value,
    pub json_files: Vec<(String, std::path::PathBuf)>,
}
```

`operation` identifies the canonical operation for application policy.
`tool` and `arguments` retain public projected names. Grouped commands include
`arguments.action`. Parsing takes the root matches, not the selected child.

For fast startup, an application can generate `registry.operations(Surface::Cli)`
and `registry.tools(Surface::Cli)` at build time. Serialize those existing JSON
values and embed them with `include_str!`. Parse both with `serde_json::from_str`,
then call `Cli::from_metadata(operations, tools)` instead of constructing the full
registry at startup. Both constructors use the same command generation, schema
validation, metadata checks, and unsupported-shape guards. Runtime preparation
still belongs to the application's existing registry or adapter.

An independent application selects CLI exposures in its own registry, then adds
its own context arguments and unrelated commands:

```rust
use clap::{Arg, Command};
use operation_contract::{Registry, clap::{Cli, Invocation}};
use std::{error::Error, ffi::OsString};

fn parse(registry: &Registry, args: Vec<OsString>) -> Result<Invocation, Box<dyn Error>> {
    let cli = Cli::new(registry)?;
    let commands = cli.commands().into_iter().map(|command| {
        command.arg(Arg::new("workspace").required(true))
    });
    let matches = Command::new("example").subcommands(commands)
        .try_get_matches_from(args)?;
    Ok(cli.parse(&matches)?)
}
```

Generated argument IDs use external projected field names, even when long names
differ. Applications can inspect raw values with `ArgMatches::get_raw`.
The `__operation_contract_` ID prefix and the `help` and `version` IDs are reserved.
Do not replace generated parsers or add colliding argument IDs or long names.
The application must recognize its unrelated commands before calling `Cli::parse`.

Before preparation, the application reads each pending JSON file under its own
size, symlink, and file-type policy. It inserts the parsed value into `arguments`
under the supplied external field name. Then it calls
`Registry::prepare(Surface::Cli, &invocation.tool, invocation.arguments)` or its
existing adapter. The registry remains authoritative for the completed request.
This module performs no file reads, admission, startup, transport, or dispatch.

## Presentation metadata

Each projected operation can carry this optional namespace:

```json
{"cli":{
  "after_help":"Application-specific CLI guidance.",
  "required":["view"],
  "required_unless":{"save_path":["image"]},
  "conflicts":[["duration_ms","step_ms"]],
  "arguments":{
    "view":{"long":"view-json","help":"Inline JSON.",
            "json_file":{"long":"view","help":"Read JSON from a file."}},
    "button":{"values":["left","middle","right"]}
  }
}}
```

References use selected external field names. `values` narrows valid schema
strings; it does not replace schema validation. Unknown metadata, invalid
references, conflicting declarations, and duplicate long names fail construction.
Default long names replace underscores with hyphens. Supplied grouped-action
`after_help` values must agree; guidance appears on the tool.

A field's inline argument and JSON-file argument form one exclusive group.
Either source satisfies required fields, `required_unless`, and conflict rules,
also inside grouped actions. `required_unless` means at least one listed field
must be supplied when the target field is absent. Defaults do not count as
explicit argument sources for these presentation relationships.

## Supported shapes and limits

- Object request roots, including local-reference and `allOf` property declarations.
- Root constraint-only unions and boolean conjuncts, without branch-defined fields.
- Strings, booleans, exact signed/unsigned 64-bit integers, and finite scalar numbers.
- Schema defaults, descriptions, enums, ranges, and other field constraints.
- Inline JSON objects, arrays, nullable fields, and constrained heterogeneous unions.
- Local JSON-pointer references, including recursive objects inside JSON fields.

Boolean flags set `true`. A boolean with a true default, or one that cannot accept
`true`, takes an explicit JSON boolean value. Optional flags without defaults do
not insert a false value. Negative numeric arguments do not require `=`.
Pure strings take literal text. Nullable and heterogeneous unions take JSON,
including quoted JSON strings. JSON-file alternatives require JSON-shaped fields.
Scalar integer overflow, nonfinite floats, and floating underflow fail parsing.
JSON values retain their JSON precision, including nested full-width integers.

Field validation uses the core offline `SchemaValidator::for_subschema` API,
with the original reference scope. Complete inline requests also use the projected
root validator. Requests with pending files need final registry validation after
file loading. File inputs never create placeholder argument values.

This is not a general JSON Schema form generator. Unconstrained fields, root
unions with alternative property declarations, recursive root-property discovery,
anchor or percent-encoded discovery references, and dynamic discovery references fail clearly. Nested validation
remains the core validator's responsibility. Arbitrary object keys cannot become
flags. This module adds no positional routing, short flags, environment sources,
format conversions, macros, or runtime authorization.

Run the focused consumer tests with:

```sh
cargo test -p operation-contract --features clap --test clap_consumer --test clap_sources
```

## Migrating from 0.1

Replace the `operation-contract-clap = "0.1"` dependency with the core dependency
shown above. Change `use operation_contract_clap::{Cli, Error, Invocation}` to
`use operation_contract::clap::{Cli, Error, Invocation}`.
Keep a direct `clap` dependency when your application uses its builders or error types.
The adapter API and parsing behavior remain unchanged.

The separate adapter crate is not part of the 0.2 workspace.
There is no compatibility crate or re-export at the old path.
The published 0.1 crates remain available on crates.io for existing consumers.
