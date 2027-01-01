# Continuous integration

Pull requests to `develop` and `main` run [CI](../.github/workflows/ci.yml)
on Ubuntu 24.04 and Windows Server 2025 x64. Keep the two check names
stable so branch rules can require both. A new revision cancels earlier
runs of the same PR. A failure on one platform leaves the other running.

## Local reproduction

Use the repository toolchain. Start at the workspace root with a clean
checkout and run the following in order.

```sh
cargo build --locked --workspace --profile test --bins --examples --tests --timings
cargo xtask fmt --check
cargo test --locked --workspace --no-fail-fast
CARGO_BUILD_WARNINGS=deny cargo clippy --locked --workspace --all-targets
```

In PowerShell set `$env:CARGO_BUILD_WARNINGS = "deny"` before Clippy.
The workflow turns off incremental compilation and debug symbols in dev
and test profiles. Assertions and overflow checks stay enabled. CI uses
the already built xtask executable for the formatting check on Linux.
Fix formatting locally with `cargo xtask fmt` and commit the result.

The build and tests share a profile and target directory on each runner.
Cargo can still compile a unit test harness separately from a library.
The regular test command includes doctests. Clippy analyses all targets,
including standalone benchmarks, without running those benchmarks.
The native backend uses the pinned Rust compiler's LLVM backend. No
separate LLVM installation or cache is required.

## End-to-end checks

The same jobs run the standard library, Python host client and editor
transcript against the binaries from the build. Use Python 3.13 without
optimisation so assertions remain enabled. No Python packages are needed.

```sh
target/debug/xtask stdlib --cli target/debug/millrace
python -X utf8 -B clients/python/acceptance.py target/debug/millrace
python -X utf8 -B crates/millrace-lsp/tests/editor.py target/debug/millrace-lsp
```

Append `.exe` to each executable path on Windows. The Python client
covers study export, replay, diagnostics and permissions. The transcript
checks the shared LSP server independently of either IDE's packaging.

## Cache and timings

PRs read dependency caches. A trusted push to either base branch refreshes
them when manifests, the lockfile, toolchain, Cargo configuration or CI
workflow changes. A manual run on a base branch can also populate an empty
cache. Keep caches separate by toolchain, platform and profile. Never
publish credentials, research inputs, workspace executables or the whole
target directory as dependency caches.

Use the Actions job timeline to compare checkout, cache restoration,
build, tests and lint independently. The summary records the cache result
and final target directory size. Download the per-platform Cargo timing
report for more detail about compilation and linking. Compare warm runs
on equivalent revisions and distinguish queue time from execution time.
