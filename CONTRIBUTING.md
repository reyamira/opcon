# Contributing to Operation Contract

## Start here

Read the [project overview](README.md), [core guide](crates/operation-contract/README.md), and [Clap guide](crates/operation-contract/CLAP.md).
See the [changelog](CHANGELOG.md) for version changes and migration steps.

Use Rust 1.93 or later. Run the release checks with current stable Rust, rustfmt, and Clippy.
The generated TypeScript check also needs Node.js and npm.
Run commands from the repository root.

Start with the [queue quickstart](docs/queue.md):

```sh
cargo run -p operation-contract --features clap --example queue -- jobs enqueue --title report
```

It shows CLI parsing, MCP metadata, request preparation, and local tarpc dispatch without a server.

## Find the change owner

| Area | Implementation | Examples or tests |
| --- | --- | --- |
| Service expansion | [Macro crate](crates/operation-contract-macros/src/lib.rs) | [Service consumer](crates/operation-contract/tests/counter.rs) |
| Exposure rules and validation | [Registry](crates/operation-contract/src/registry.rs), [schema validation](crates/operation-contract/src/schema.rs) | [Registry tests](crates/operation-contract/tests/registry.rs) |
| TypeScript bindings | [TypeScript generator](crates/operation-contract/src/typescript.rs) | [Type boundary example](crates/operation-contract/examples/type_boundary.rs) |
| CLI parsing | [Clap adapter](crates/operation-contract/src/clap) | [Consumer tests](crates/operation-contract/tests/clap_consumer.rs), [argument source tests](crates/operation-contract/tests/clap_sources.rs) |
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

Run the affected package's tests with `cargo test -p <package>`.
For adapter changes, run `cargo test -p operation-contract --features clap --test clap_consumer --test clap_sources`.
Before opening a pull request, check both default and feature-enabled builds:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --features operation-contract/clap --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --features operation-contract/clap --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --features operation-contract/clap --locked
cargo run --locked -p operation-contract --example type_boundary > target/contract.ts
npm exec --yes --package=typescript@6.0.3 -- tsc --strict --noEmit --target esnext target/contract.ts
```

Default builds must not activate Clap, including normal and build dependencies:

```sh
cargo tree --workspace --locked --edges normal,build --prefix none --format '{p}' > target/default-dependencies.txt
if grep -Eq '^clap([_ -]|$)' target/default-dependencies.txt; then
  echo "Default builds must not depend on Clap" >&2
  exit 1
fi
```

`Cargo.lock` contains optional Clap packages for feature-enabled builds.
Their presence in the lockfile does not activate the feature.
The queue tutorial and both CLI integration tests require `clap`.
The macro crate stays separate and the core re-exports `service`.

Unless explicitly stated otherwise, contributions are dual-licensed under MIT or Apache-2.0, at the recipient's choice.

## Preparing a release

Keep `workspace.package.version` and the exact `operation-contract-macros` dependency version in the root `Cargo.toml` in sync.
The workspace contains only `operation-contract` and `operation-contract-macros`.
Refresh `Cargo.lock` and review the dependency changes.
Run the following checks from a clean checkout of the release commit:

```sh
cargo package --workspace --list --locked
cargo publish --workspace --locked --registry crates-io --dry-run
cargo publish --workspace --all-features --locked --registry crates-io --dry-run
```

Inspect both archives in `target/package/`. Check that each includes its README and both licenses.
The core archive must also include `CLAP.md`, the adapter module, its tests, and the queue example.
The normalized manifests must use registry versions, not local paths.
Confirm that the core's Clap dependency is optional, `clap` enables it, and default features remain empty.
Tag the reviewed commit on `main` as `vX.Y.Z`. A tag alone never uploads a crate.

### Existing publications

Version 0.1.0 is already published, including the separate `operation-contract-clap` crate.
Those immutable packages remain available on crates.io.
Version 0.2.0 publishes only the macro and core crates, in that dependency order.
Do not republish or remove 0.1.0, and do not publish a 0.2 compatibility adapter crate.

### Subsequent releases

Configure a protected GitHub environment called `crates-io` with required reviewers and release-tag restrictions. Protect the `v*` tags against changes.
For both active crates, register `reyamira/operation-contract`, `release.yml`, and the `crates-io` environment as the trusted publisher.

Only after release approval, manually dispatch `release.yml` on the reviewed tag:
`gh workflow run release.yml --ref vX.Y.Z -f version=X.Y.Z`.
Review the two-crate preflight, default dependency guard, and both CI configurations before approving the environment.
The workflow exchanges GitHub's identity token for a temporary crates.io token.

If an upload times out, inspect the registry before retrying. Published versions are immutable. If only part of the release landed, confirm its contents and publish only the missing packages from the same tag in dependency order.
