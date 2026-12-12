# Contributing to OpCon

## Start here

Read the [project overview](README.md), [core guide](crates/opcon/README.md), and [Clap guide](crates/opcon/CLAP.md).
See the [changelog](CHANGELOG.md) for version changes and migration steps.

Use Rust 1.93 or later. Run the release checks with current stable Rust, rustfmt, and Clippy.
The generated TypeScript check also needs Node.js and npm.
Run commands from the repository root.

Start with the [queue quickstart](docs/queue.md):

```sh
cargo run --locked -p opcon --features clap --example queue -- jobs enqueue --title report
```

It shows CLI parsing, MCP metadata, request preparation, and local tarpc dispatch without a server.

## Find the change owner

| Area | Implementation | Examples or tests |
| --- | --- | --- |
| Service expansion | [Macro crate](crates/opcon-macros/src/lib.rs) | [Service consumer](crates/opcon/tests/counter.rs) |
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

Run the affected package's tests with `cargo test --locked -p <package>`.
For adapter changes, run `cargo test --locked -p opcon --features clap --test clap_consumer --test clap_sources`.
Before opening a pull request, check both default and feature-enabled builds:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --features opcon/clap --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --features opcon/clap --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --features opcon/clap --locked
cargo run --locked -p opcon --example type_boundary > target/contract.ts
npm exec --yes --package=typescript@6.0.3 -- tsc --strict --noEmit --target esnext target/contract.ts
```

CI must check default features and `opcon/clap` on stable Rust and the minimum supported Rust version.
Keep the generated TypeScript check, package dry runs, and default dependency guard in CI.
Use package names `opcon` and `opcon-macros`, not the repository name, in Cargo commands and release preflight checks.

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
The macro crate stays separate and the core re-exports `#[opcon::service]`.

Unless explicitly stated otherwise, contributions are dual-licensed under MIT or Apache-2.0, at the recipient's choice.

## Preparing a release

Keep `workspace.package.version` and the exact `opcon-macros` dependency version in the root `Cargo.toml` in sync.
For 0.3.0, the macro dependency must use `version = "=0.3.0"` alongside its local path.
The workspace contains only `opcon` and `opcon-macros`, under `crates/opcon` and `crates/opcon-macros`.
Keep the repository URL `https://github.com/reyamira/operation-contract`; the repository and previous tags retain their names.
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
Confirm that the core's Clap dependency is optional, `clap` enables it, and default features remain empty.
Tag the reviewed commit on `main` as `vX.Y.Z`. A tag alone never uploads a crate.

### Existing publications

Versions 0.1.0 and 0.2.0 were published under the Operation Contract names.
Version 0.1.0 includes `operation-contract`, `operation-contract-macros`, and the separate `operation-contract-clap` crate.
Version 0.2.0 includes only `operation-contract` and `operation-contract-macros`; its core contains the optional Clap adapter.
Those immutable packages remain available on crates.io.
Do not republish or remove them, and do not publish a compatibility adapter package.

### First publication of the new names

The first `opcon` and `opcon-macros` publications require separate registry setup, even though the repository is unchanged.
Confirm name availability and obtain a crates.io API token with permission to create both packages.
After release approval, publish `opcon-macros` before `opcon`, using the reviewed tag and the same version:

```sh
cargo publish -p opcon-macros --locked --registry crates-io
cargo publish -p opcon --locked --registry crates-io
```

Use the API token through Cargo's credential mechanism. Do not store it in the repository.
Do not assume trusted-publisher settings for the old names apply to the new packages.
After the first uploads, configure trusted publishing for both new packages before using the release workflow for subsequent versions.

### Subsequent releases

Configure a protected GitHub environment called `crates-io` with required reviewers and release-tag restrictions. Protect the `v*` tags against changes.
For `opcon` and `opcon-macros`, register `reyamira/operation-contract`, `release.yml`, and the `crates-io` environment as the trusted publisher.

Before dispatch, confirm that release preflight requires exactly `opcon` and `opcon-macros`, matching versions, and the exact macro dependency pin.
Confirm that CI covers default features and `opcon/clap`, with package dry runs and the default dependency guard.
Only after release approval, manually dispatch `release.yml` on the reviewed tag:
`gh workflow run release.yml --ref vX.Y.Z -f version=X.Y.Z`.
Review the two-crate preflight and both CI configurations before approving the environment.
The workflow exchanges GitHub's identity token for a temporary crates.io token.

If an upload times out, inspect the registry before retrying. Published versions are immutable.
If only part of the release landed, confirm its contents and publish only the missing packages from the same tag in dependency order.
