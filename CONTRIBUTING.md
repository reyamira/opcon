# Contributing to Operation Contract

Use Rust 1.93 or later. Run the release checks with current stable Rust, rustfmt, and Clippy.
The generated TypeScript check also needs Node.js and npm.

## Making a change

- Change service expansion in `operation-contract-macros`, validation and bindings in `operation-contract`, and command parsing in `operation-contract-clap`.
- Keep file access, transport, authorization, and application state in the consuming application.
- For a change to a public argument, test one accepted call and one invalid call. Check that rejected requests cannot reach the handler.
- When revising generated output, check the public schemas, TypeScript declarations, and contract fingerprints. Document incompatible changes before releasing them.
- Use synthetic inputs in issues and examples. Do not include credentials or private payloads.

Run the affected package's tests with `cargo test -p <package>`. Before opening a pull request, run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
cargo run --locked -p operation-contract --example type_boundary > target/contract.ts
npm exec --yes --package=typescript@6.0.3 -- tsc --strict --noEmit --target esnext target/contract.ts
```

Unless explicitly stated otherwise, contributions are dual-licensed under MIT or Apache-2.0, at the recipient's choice.

## Preparing a release

Keep `workspace.package.version` and both exact workspace dependency versions in the root `Cargo.toml` in sync. Refresh `Cargo.lock` and review the dependency changes.
Run the following checks from a clean checkout of the release commit:

```sh
cargo package --workspace --list --locked
cargo publish --workspace --locked --registry crates-io --dry-run
```

Inspect each archive in `target/package/`. Check that it includes its README and both licenses. The normalized manifests must use registry versions, not local paths.
Tag the reviewed commit on `main` as `vX.Y.Z`. A tag alone never uploads a crate.

### First publication only

[crates.io requires an API token for the first release](https://crates.io/docs/trusted-publishing). Confirm ownership, license terms, account email verification, and availability of all three names first.
Use a short-lived token with permission to create the packages. Authenticate locally with `cargo login`. Never store a token in this repository.

**Only after release approval**, run `cargo publish --workspace --locked --registry crates-io` from the reviewed tag. Cargo orders the macro, core, and Clap packages by dependency. Revoke the bootstrap token afterward.

### Subsequent releases

Configure a protected GitHub environment called `crates-io` with required reviewers and release-tag restrictions. Protect the `v*` tags against changes.
For each crate, register `reyamira/operation-contract`, `release.yml`, and the `crates-io` environment as its trusted publisher.

Manually dispatch `release.yml` on the release tag, for example `gh workflow run release.yml --ref vX.Y.Z -f version=X.Y.Z`. Review the preflight and CI results before approving the environment. The workflow exchanges GitHub's identity token for a temporary crates.io token.

If an upload times out, inspect the registry before retrying. Published versions are immutable. If only part of the release landed, confirm its contents and publish only the missing packages from the same tag in dependency order.
