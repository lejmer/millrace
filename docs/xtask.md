# Repository tasks

Run `cargo xtask --help` from the repository root to list the available
commands. The [Cargo alias](../.cargo/config.toml) builds and runs the
[task runner](../xtask) with the pinned Rust toolchain. The toolchain
includes rustfmt. No separate task runner installation is needed.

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
