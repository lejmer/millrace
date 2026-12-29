# Repository tasks

Run `cargo xtask --help` from the repository root to list the available
commands. The [Cargo alias](../.cargo/config.toml) builds and runs the
[task runner](../xtask) with the pinned Rust toolchain. The toolchain
includes rustfmt. No separate task runner installation is needed.

## Build and check the standard library

```sh
cargo xtask stdlib
cargo xtask stdlib --release
```

The first command builds the development toolchain. The second selects
the release profile. Cargo rebuilds the bundled [library](../stdlib/README.md)
when a module or its compiler changes. Fresh builds reuse the generated
files under Cargo's output directory. Neither command installs anything.

The task and the frontend build share a recursive scan of `stdlib/std`.
The task passes all sorted sources to `millrace check --progress always -v`.
This explicit source check runs even on a fresh build. It uses the CLI's
regular progress, diagnostics, elapsed time and module report. A failed
build or check exits unsuccessfully. Normal compiler builds already include
the library, so users need no separate setup step.

## Build the CLI

Run `cargo build --locked --release -p millrace-cli` to compile the CLI
without installing it. See [running the examples](../examples/README.md#run-the-examples)
for ways to invoke it from the repository root.

## Test the workspace

Run `cargo test --locked --workspace` from the repository root.

## Format Rust sources

Before opening every pull request, run

```sh
cargo xtask fmt
cargo xtask fmt --check
```

Review the changes and include them in the pull request. Repeat both
commands after editing the sources.

The first command runs `cargo fmt --all` with the repository's
[rustfmt settings](../rustfmt.toml). It then uses Rust syntax trees to add
paragraph breaks between functions, around groups of bindings and multiline
statements, and before returned expressions. It removes excess blank lines
and blank lines inside lists. Consecutive imports and file module declarations
stay together. Attributes and documentation stay with the item they describe.

The `--check` option leaves source files unchanged. It exits unsuccessfully
if rustfmt reports a diff, the spacing pass reports a violation, or either
tool fails. If rustfmt finds a difference, fix that first. The spacing pass
uses the line boundaries produced by rustfmt.

## Tool sources

The [Rust style library](../tools/rust-style), its
[prose dependency](../tools/prose-style) and the rustfmt settings come from
[Bray at e4e12ba](https://github.com/lejmer/bray/tree/e4e12bac46eee35bca6543c8a2d8333ab5f6aebf).
The two libraries retain [Bray's AGPL-3.0-only license](../tools/LICENSE).
Millrace adds item separation and formatting-only entry points to the Rust
library. The task runs the mechanical spacing rules independently of Bray's
broader lint policy.
