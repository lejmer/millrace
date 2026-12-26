# Bundled standard library compilation

[Probe](../../crates/millrace-frontend/examples/stdlib.rs) for the
[standard library](../../stdlib/README.md). Run from the repository root.

```sh
cargo run --locked --release -p millrace-frontend --example stdlib
```

The same probe was built against `cbe0a65` and the bundled compiler.
Windows x86-64, Intel family 6 model 198, 24 logical CPUs, one worker,
Rust 1.100.1, release profile, instrumented system allocator. One warm-up
pair then five alternating baseline and current process pairs. Each
process checks 1, 100 and 1,000 newly constructed workspaces per input,
in order. Each check creates a source snapshot, attaches the library
and collects diagnostics for every file. No application-level query
results survive a workspace. The process shares decoded syntax. All
checks succeeded. The probe excludes Cargo, CLI startup, file reads,
rendering, simulation and data export.

## Results

Median elapsed milliseconds for 1,000 workspaces, with min–max.
Allocation counts, reallocations and allocated bytes are per workspace.

| Source | Before | Bundled | Before allocations / reallocations / bytes | Bundled allocations / reallocations / bytes |
| --- | ---: | ---: | ---: | ---: |
| Empty module | 113.1 (107.7–134.6) | 34.7 (32.3–35.6) | 750 / 65 / 106,447 | 286 / 7 / 28,989 |
| One Bernoulli call | 133.8 (128.8–156.9) | 59.2 (57.1–62.8) | 981 / 107 / 137,442 | 523 / 34 / 58,890 |
| Four traders | 297.8 (281.7–318.7) | 211.4 (200.0–242.7) | 2,014 / 228 / 308,816 | 1,534 / 135 / 227,712 |

The first empty workspace in each process took a median 570 µs before
and 313 µs after. It includes decoding and sharing both images, which
cost 328 allocations and 66,541 allocated bytes in the new build.
The single-call case at one workspace varied from 203–429 µs before
and 272–334 µs after. At 100 workspaces the median elapsed milliseconds
were 11.76 → 3.98 empty, 13.87 → 6.02 for one call and 32.41 → 22.12
for the traders. Sampled process peak working sets at 5 ms intervals
were 7.11–7.21 MB before and 7.13–7.14 MB after. The probe does not
isolate the extra cost of building host dependencies in a clean Cargo
build, or measure latency percentiles for interactive edits.

## Scope

The frontend retains decoded green blocks for the process lifetime.
Indexing still visits the library and allocates workspace scopes. A
reachable body is decoded and relocated for the caller. The combined
plan is checked and lowered normally. Generic instantiations and modules
with workspace dependencies still need their calling context. Compare
[the parity tests](../../crates/millrace-frontend/tests/stdlib.rs) for
source ranges, callable indices, results, sharing and invalidation.
