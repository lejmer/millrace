# Repository tasks

Run `cargo xtask --help` from the repository root to list the available
commands. The [Cargo alias](../../.cargo/config.toml) builds and runs the
[task runner](../../xtask) with the pinned Rust toolchain. The toolchain
includes rustfmt. No separate task runner installation is needed.

## JetBrains IDEs

Use an installed local JetBrains IDE with LSP support from the 2026.2
series or newer. Extract the [Kotlin 2.5.0 compiler](https://github.com/JetBrains/kotlin/releases/tag/v2.5.0)
archive `kotlin-compiler-2.5.0.zip` under `target/tools/` so that
`target/tools/kotlinc/lib/kotlin-compiler.jar` exists. To keep the compiler
across `cargo clean`, extract it elsewhere and set `KOTLIN_HOME` to the
`kotlinc` directory or pass `--kotlin-home <directory>`.

Close the target IDE before updating. Run one of the following commands
and restart the IDE.

```sh
cargo xtask jetbrains --ide PyCharm
cargo xtask jetbrains --ide RustRover
cargo xtask jetbrains --ide "IntelliJ IDEA"
```

With no `--ide`, xtask uses `MILLRACE_IDE` or searches common installation
directories, preferring PyCharm, then RustRover. Pass the IDE installation
directory directly for a custom location or to select an exact version.
Pass `--plugins-dir` to override the default per-version plugin directory.
The installer only replaces a Millrace directory it recognises.

The IDE provides its own Java runtime and compile classpath via
`product-info.json`. The build uses the Kotlin compiler directly, targets
JVM 21 and uses the IDE's Kotlin runtime. It selects Kotlin's standard JAR
reader to avoid deprecated JVM calls in the experimental reader.
Once the compiler and locked Cargo dependencies are available the build
can run offline. No Gradle installation or separate IDE SDK is required.

| Option | Effect |
| --- | --- |
| `--package` or `--package-only` | Write `target/millrace-jetbrains-<os>-<architecture>.zip` without installing. |
| `--test-protocol` | Install the ZIP into a temporary directory and run the shared editor transcript against the extracted server. |
| `--test` | Also compile a test-only plugin and launch an isolated headless IDE on a disposable Sundvik project. |

Both editor test modes use Python 3 (`python` on Windows and `python3`
elsewhere). The full test requires permission to bind the IDE's local
instance socket. Failures retain the profile and `test.log` under the
printed directory. The test plugin stays out of the release archive.
See [editor usage and offline installation](../../clients/jetbrains/README.md).

## VS Code

Install Node.js 22 or newer with npm and put the VS Code CLI on `PATH`.
Use a local desktop installation of VS Code 1.90 or later.

```sh
cargo xtask vscode
```

This builds the locked release server, restores the locked npm packages,
type-checks and bundles the TypeScript client, packages the host-specific
VSIX under `target/` and installs it using `code --install-extension` with
`--force`. Reload open windows after installation. Use `--code code-insiders`
(or the path to the CLI, including `.cmd` on Windows) for another installation.

The build pins `@vscode/vsce` to `4.1.2-15`, a prerelease that uses
Secretlint 14's built-in recommended rules and supports patched
`minimatch` versions. Stable 4.1.1 still imports the deprecated preset.
When moving back to a stable version, run `npm audit` in `clients/vscode`
and repeat `cargo xtask vscode --test-protocol` from the repository root.

If Node reports `DEP0169` during installation, set `NODE_OPTIONS` to
`--trace-deprecation` for one run and check the stack. On VS Code 1.151.1,
`cliProcessMain.js` calls `url.parse()` while fetching Marketplace metadata
for the installed VSIX. See [the VS Code report](https://github.com/microsoft/vscode/issues/326998).
Use `--package-only` to isolate the build from the editor installer.
Investigate any trace originating in the build or the extension separately.

| Command | Effect |
| --- | --- |
| `cargo xtask vscode --package-only` | Print the VSIX path without invoking VS Code. |
| `cargo xtask vscode --test-protocol` | Install into a temporary profile, run the installed server and compare its diagnostics with the CLI. |
| `cargo xtask vscode --test` | Also run the installed extension in an isolated desktop extension host. Requires a graphical session. |

Both VS Code test modes also require Python 3 for the shared editor transcript.
The tests use disposable copies of the examples and leave the normal
profile alone. A failed installation or host run retains the test directory
under `target/vscode-test-*` for its logs. A missing success marker fails
the task even when the editor launcher exits with status zero.

For offline installation, copy the VSIX to a machine with the same OS
and architecture. Use **Extensions → Install from VSIX…** or
`code --install-extension path/to/millrace-win32-x64.vsix --force` for
a Windows x64 package. The extension needs no npm, Rust or separate
Millrace installation at runtime. See the [editor checks](../design/frontend.md#m110-editor-and-language-server-readiness).

## Build and check the standard library

```sh
cargo xtask stdlib
cargo xtask stdlib --release
```

The first command builds the development toolchain. The second selects
the release profile. Cargo rebuilds the bundled [library](../../stdlib/README.md)
when a module or its compiler changes. Fresh builds reuse the generated
files under Cargo's output directory. Neither command installs anything.

When testing an existing executable, use `cargo xtask stdlib --cli target/debug/millrace`
(append `.exe` on Windows). This runs the same check without launching Cargo
to build the CLI. The option cannot be combined with `--release`.

The task and the frontend build share a recursive scan of `stdlib/std`.
The task passes all sorted sources to `millrace check --progress always -v`.
This explicit source check runs even on a fresh build. It uses the CLI's
regular progress, diagnostics, elapsed time and module report. A failed
build or check exits unsuccessfully. Normal compiler builds already include
the library, so users need no separate setup step.

## Build the CLI

Run `cargo build --locked --release -p millrace-cli` to compile the CLI
without installing it. See [running the examples](../../examples/README.md#run-the-examples)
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
[rustfmt settings](../../rustfmt.toml). It then uses Rust syntax trees to add
paragraph breaks between functions, around groups of bindings and multiline
statements, and before returned expressions. It removes excess blank lines
and blank lines inside lists. Consecutive imports and file module declarations
stay together. Attributes and documentation stay with the item they describe.

The `--check` option leaves source files unchanged. It exits unsuccessfully
if rustfmt reports a diff, the spacing pass reports a violation, or either
tool fails. If rustfmt finds a difference, fix that first. The spacing pass
uses the line boundaries produced by rustfmt.

## Tool sources

The [Rust style library](../../tools/rust-style), its
[prose dependency](../../tools/prose-style) and the rustfmt settings come from
[Bray at e4e12ba](https://github.com/lejmer/bray/tree/e4e12bac46eee35bca6543c8a2d8333ab5f6aebf).
The two libraries retain [Bray's AGPL-3.0-only license](../../tools/LICENSE).
Millrace adds item separation and formatting-only entry points to the Rust
library. The task runs the mechanical spacing rules independently of Bray's
broader lint policy.
