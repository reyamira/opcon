# Contributing to OpCon

## Start here

Read the [project overview](README.md), [core guide](crates/opcon/README.md), and [Clap guide](crates/opcon/CLAP.md).
See the [changelog](CHANGELOG.md) for version changes and migration steps.

Use Rust 1.93 or later. Run the release checks with current stable Rust, rustfmt, and Clippy.
The generated TypeScript check also needs Node.js and npm.
Run commands from the repository root.

Start with the [queue quickstart](docs/queue.md):

```sh
cargo run --locked -p opcon --no-default-features --features clap --example queue -- jobs enqueue --title report
```

It uses plain `fn` methods for CLI parsing, MCP metadata, request preparation, and local synchronous dispatch without tarpc.

## Find the change owner

| Area | Implementation | Examples or tests |
| --- | --- | --- |
| Service declaration and dispatch | [Shared model](crates/opcon-macros/src/model.rs), [local handlers](crates/opcon-macros/src/local.rs), [tarpc adapter](crates/opcon-macros/src/tarpc.rs) | [Local dispatch](crates/opcon/tests/local.rs), [counter consumer](crates/opcon/tests/counter.rs) |
| Exposure rules and validation | [Registry](crates/opcon/src/registry.rs), [schema validation](crates/opcon/src/schema.rs) | [Registry tests](crates/opcon/tests/registry.rs) |
| TypeScript bindings | [TypeScript generator](crates/opcon/src/typescript.rs) | [Type boundary example](crates/opcon/examples/type_boundary.rs) |
| CLI parsing | [Clap adapter](crates/opcon/src/clap) | [Consumer tests](crates/opcon/tests/clap_consumer.rs), [argument source tests](crates/opcon/tests/clap_sources.rs) |
| CI and publishing | [CI workflow](.github/workflows/ci.yml), [release workflow](.github/workflows/release.yml) | [Release procedure](#preparing-a-release) |

## Report drift

Use synthetic inputs in issues and examples. Do not include credentials or private payloads.
For disagreements between surfaces or generated output, include:

- A minimal service declaration, request types, and exposure rules.
- Crate versions, Rust version, enabled features, and the exact command or arguments.
- Expected behavior and actual output, including the relevant schema, CLI error, prepared request, or TypeScript declaration.
- Contract versions and fingerprints if the mismatch involves a generated client.
- Whether a rejected request reached the handler.

Keep the example small enough to identify which rule differs between the CLI, MCP schema, canonical request, or TypeScript client.

## Make a change

- Keep file access, transport, authorization, and application state in the consuming application.
- For a change to a public argument, test one accepted call and one invalid call. Check that rejected requests cannot reach the handler.
- When revising generated output, check the public schemas, TypeScript declarations, and contract fingerprints. Document incompatible changes before releasing them.

In a pull request, explain the drift or behavior change, its cause, and the affected surfaces.
Include reproduction steps, the checks you ran, and any compatibility impact.
Link the issue when one exists.

## Run checks

The independent features are `tarpc`, `typescript`, and `clap`.
Both crates have empty default features for Rust-only contracts.
Enable `tarpc` for RPC or `typescript` for TypeScript bindings.
Use `--features clap` for local CLI contracts without tarpc or TypeScript dependencies.

Run the affected package's tests with `cargo test --locked -p <package>`.
For adapter changes, run `cargo test --locked -p opcon --features clap --test clap_consumer --test clap_sources`.
Before opening a pull request, check default builds, all features, and each feature separately:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --all-features --locked
cargo check -p opcon --lib --locked --no-default-features
for features in tarpc typescript clap; do
  cargo test -p opcon --lib --tests --locked --no-default-features --features "$features"
done
cargo check -p opcon --example queue --locked --no-default-features --features clap
cargo run --locked -p opcon --features typescript --example type_boundary > target/contract.ts
npm exec --yes --package=typescript@6.0.3 -- tsc --strict --noEmit --target esnext target/contract.ts
```

CI checks default builds and all features on stable Rust and the minimum supported Rust version.
It also builds the minimal library and tests contracts with each feature separately.
Keep one generated TypeScript check, with `typescript` enabled explicitly, and package dry runs for defaults and all features.
Keep the default and Clap-only dependency guards.
Use the package names `opcon` and `opcon-macros` in Cargo commands and release preflight checks.

Default builds must not activate Clap, tarpc, ts-rs, or tokio in normal or build dependencies:

```sh
cargo tree --workspace --locked --edges normal,build --prefix none --format '{p}' > target/default-dependencies.txt
if grep -Eq '^(clap|tarpc|ts-rs|tokio)([_ -]|$)' target/default-dependencies.txt; then
  echo "Default builds must not depend on Clap, tarpc, ts-rs, or tokio" >&2
  exit 1
fi
```

Contracts with no default features or with `clap` alone must exclude tarpc, ts-rs, and tokio from normal and build dependencies:

```sh
for features in '' clap; do
  cargo tree -p opcon --locked --no-default-features --features "$features" --edges normal,build --prefix none --format '{p}' > target/local-dependencies.txt
  if grep -Eq '^(tarpc|ts-rs|tokio)([_ -]|$)' target/local-dependencies.txt; then
    echo "Local contracts must not depend on tarpc, ts-rs, or tokio" >&2
    exit 1
  fi
done
```

`Cargo.lock` contains optional packages for all feature-enabled builds.
Their presence in the lockfile does not activate a feature.
The queue tutorial and both CLI integration tests require `clap`.
The queue example also works with `--no-default-features --features clap`.
The macro crate stays separate and the core re-exports `#[opcon::service]`.

Unless explicitly stated otherwise, contributions are dual-licensed under MIT or Apache-2.0, at the recipient's choice.

## Preparing a release

Keep `workspace.package.version` and the exact `opcon-macros` dependency version in the root `Cargo.toml` in sync.
For example, use `version = "=0.5.0"` and `default-features = false` alongside the macro crate's local path for 0.5.0.
The workspace contains only `opcon` and `opcon-macros`, under `crates/opcon` and `crates/opcon-macros`.
Both packages must use the repository URL `https://github.com/reyamira/opcon`.
Keep the exact `schemars`, `tarpc`, and `ts-rs` version requirements from the [dependency guide](crates/opcon/README.md#dependencies-and-versions).
Refresh `Cargo.lock` and review the dependency changes. Keep `--locked` in release and CI commands.
Run the following checks from a clean checkout of the release commit:

```sh
cargo package --workspace --list --locked
cargo publish --workspace --locked --registry crates-io --dry-run
cargo publish --workspace --all-features --locked --registry crates-io --dry-run
```

Inspect both archives in `target/package/`. Check that each includes its README and both licenses.
The core archive must also include `CLAP.md`, the adapter module, its tests, and the queue example.
The normalized manifests must use registry versions, not local paths.
Confirm that the core's `clap`, `tarpc`, and `ts-rs` dependencies are optional.
Both crates must keep empty default features.
The core must forward `tarpc` and `typescript` to the same macro feature names.
The core's `clap` feature must enable its Clap dependency independently.
Tag the reviewed commit on `main` as `vX.Y.Z`. A tag alone never uploads a crate.

### Publishing both crates

The `opcon` and `opcon-macros` names have been in use since 0.3.0.
Do not publish new versions under the older `operation-contract` names.

If trusted publishing is not configured, use Cargo's credential mechanism from the verified release checkout:

```sh
cargo publish --workspace --locked --registry crates-io
```

Cargo publishes the macro dependency before the core crate. Never commit registry credentials.

### Trusted publishing

Configure a protected GitHub environment called `crates-io` with required reviewers and release-tag restrictions. Protect the `v*` tags against changes.
For `opcon` and `opcon-macros`, register `reyamira/opcon`, `release.yml`, and the `crates-io` environment as the trusted publisher.

Before dispatch, confirm that release preflight requires exactly `opcon` and `opcon-macros`, matching versions, and the exact macro dependency pin.
Confirm that CI covers defaults, all features, and each feature alone.
Keep package dry runs, one generated TypeScript check with `typescript` enabled, and both dependency guards.
Only after release approval, manually dispatch `release.yml` on the reviewed tag:
`gh workflow run release.yml --ref vX.Y.Z -f version=X.Y.Z`.
Review the two-crate preflight and all CI jobs before approving the environment.
The workflow exchanges GitHub's identity token for a temporary crates.io token.

If an upload times out, inspect the registry before retrying. Published versions are immutable.
If only part of the release landed, confirm its contents and publish only the missing packages from the same tag in dependency order.
