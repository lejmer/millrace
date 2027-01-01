# Continuous integration

Pull requests to `develop` and `main` run [CI](../../.github/workflows/ci.yml)
on Ubuntu 24.04 and Windows Server 2025 x64. Keep the two check names
stable so branch rules can require both. A new revision cancels earlier
runs of the same PR. A failure on one platform leaves the other running.

## When the compiler runs

Both required checks report a result on every pull request. Each job
compares the proposed merge with its base. Only edits confined to the
root README, contributor guides, review notes and benchmark Markdown
skip compilation. Moving a source file into one of those directories
still counts as a deletion. When Git cannot establish the comparison,
the job runs all checks.

Keep language and design documents on the full path. Some Markdown
files are executable test inputs. Linux also checks the EBNF, coverage
matrix, positive examples and malformed programs with
`python -X utf8 -B docs/language/check.py`.

[Cross-machine qualification](qualification.md) runs separately. Only
`Verify / ubuntu-24.04` and `Verify / windows-2025` are needed as branch
checks for `main` and `develop`.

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
them when manifests, the lockfile, toolchain or Cargo configuration
changes. A manual run on a base branch can also populate an empty
cache. Keep caches separate by toolchain, platform and profile. Never
publish credentials, research inputs, workspace executables or the whole
target directory as dependency caches.

Use the Actions job timeline to compare checkout, cache restoration,
build, tests and lint independently. The summary records the cache result
and final target directory size. Download the per-platform Cargo timing
report for more detail about compilation and linking. Compare warm runs
on equivalent revisions and distinguish queue time from execution time.

## Initial measurements

The [first full run](https://github.com/lejmer/millrace/actions/runs/53071082066)
had cold caches. A [repeat after merging](https://github.com/lejmer/millrace/actions/runs/53071659248)
restored both caches. Times are approximate seconds
from the job logs, excluding the queue. Test preparation is included in
the suite time.

| Runner | Build | Test preparation | Suite | Clippy | Standard library and clients |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ubuntu, cold | 57 | 0.10 | 72 | 22 | 3 |
| Windows, cold | 122 | 0.25 | 83 | 37 | 5 |
| Ubuntu, warm | 47 | 0.14 | 111 | 19 | 4 |
| Windows, warm | 78 | 0.25 | 77 | 24 | 4 |

The warm builds finished sooner. Variation in test execution outweighed
that saving on Linux. Use multiple runs before drawing conclusions about
overall latency.

The test step reused the build on both platforms. Keep the profile and
workspace selection aligned. On a local Windows release build, selecting
the opt-in targets package by package caused two extra compilation phases
of 32.34 s and 19.58 s. Keeping the workspace features reduced preparation
to 1.57 s and ran the same 11 checks.

```sh
cargo test --locked --release --workspace --lib --tests -- --ignored --test-threads=1 --show-output
```
