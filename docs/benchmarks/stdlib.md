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

## Exact unit powers

Compare the same release probe on `6ec927f` and with rational unit powers.
Use the command and machine above. Add the `units` case to both builds.
The [diffusion case](../language/examples/diffusion.mr) runs last and
only in the new build because the baseline rejects fractional powers.
Run one warm-up pair and five measured pairs, reversing process order
each time. Inputs are fixed, including the draw in the diffusion example.
This measures compilation and checking only.

Median milliseconds for 1,000 fresh workspaces (range), and allocation
calls / reallocations / cumulative allocated bytes per workspace.

| Source | Before | Rational powers | Before allocations | Rational powers allocations |
| --- | ---: | ---: | ---: | ---: |
| Empty | 46.7 (41.7–48.0) | 42.9 (36.6–46.1) | 286 / 7 / 28,997 | 286 / 7 / 28,997 |
| Bernoulli | 86.4 (73.0–94.3) | 83.1 (70.0–89.7) | 523 / 34 / 58,898 | 523 / 34 / 58,898 |
| Integer units | 74.5 (63.2–76.0) | 69.5 (59.1–76.1) | 417 / 18 / 46,199 | 415 / 18 / 46,623 |
| Four traders | 340.8 (304.1–367.0) | 342.8 (282.6–359.8) | 1,534 / 135 / 227,720 | 1,533 / 135 / 227,680 |
| Diffusion | — | 104.6 (99.4–114.5) | — | 497 / 38 / 60,254 |

The first workspace, including library decoding, took a median 369 µs
before and 453 µs after. At 100 workspaces the integer case took 7.08
and 6.72 ms respectively. Diffusion took 10.97 ms. Process peak working
sets sampled every 8 ms were 6,972–7,008 KiB before and 7,040–7,300 KiB
after. The latter includes the additional case. Elapsed ranges overlap.
These measurements do not establish a speedup or isolate editor latency.

The unit map still shares immutable trees. Each power now occupies 16 bytes
instead of 8 per map slot, including unused capacity. Integer powers skip
fraction reduction in arithmetic. Fractional operations use bounded GCD
and checked intermediates. Raising a map takes linear work in its factors.
Combining maps copies the left tree and does logarithmic lookup per right
factor. Inference compares maps without allocating a residual tree.
The numerator and denominator stay in type metadata. No extra fields
are added to scalar values or per-path execution state. The workspace
suite checks the diffusion result, rejection of mismatched units,
arithmetic against unbounded fractions and existing market replay.

## Nested modules

Baseline `dea7037` and the probability module migration, using the release
probe above on Windows x86-64 with Rust 1.100.1. Three fresh processes per
version, baseline first. The same workloads import the relocated samplers.
Each workspace checks all documents, including the bundled sources. The
instrumented allocator counts cumulative traffic. The table gives median
elapsed milliseconds for 1,000 workspaces with the range in parentheses.
The last two columns give before / after per workspace.

| Source | Before ms | After ms | Allocations including reallocations | Allocated bytes |
| --- | ---: | ---: | ---: | ---: |
| Empty | 4,635.8 (4,473.7-4,667.8) | 3,004.8 (2,917.0-3,053.1) | 29,821 / 15,810 | 3,353,717 / 1,922,569 |
| Bernoulli | 4,729.5 (4,563.7-4,888.4) | 2,977.7 (2,945.1-2,995.5) | 30,075 / 16,058 | 3,379,122 / 1,951,417 |
| Units | 4,594.1 (4,468.8-4,628.2) | 3,229.0 (3,056.7-3,254.9) | 29,964 / 15,952 | 3,372,431 / 1,940,819 |
| Traders | 4,662.4 (4,651.2-4,713.8) | 3,204.2 (3,203.2-3,274.4) | 31,178 / 17,318 | 3,542,213 / 2,138,140 |
| Diffusion | 4,492.1 (4,486.8-4,554.0) | 2,986.4 (2,943.6-3,449.4) | 30,099 / 16,095 | 3,398,102 / 1,969,338 |

Median first empty check was 8.33 ms before and 6.29 ms after. For 100
empty workspaces those times were 495.47 and 328.68 ms. Process peak
working sets sampled every 70 ms were 11.44-12.00 MB before and
10.94-11.08 MB after. The machine was shared and unpinned.

Splitting the modules alone raised allocation traffic on the empty case
from 3,353,717 to 3,451,942 bytes. The build now checks dependent
procedures once against the full bundle. An unchanged workspace reuses
clean diagnostics while reached calls still bind with the caller's types.
The measurements exclude the extra host build work and do not predict
the cost of editing a standard module or the speed of a simulation.
See the [execution probe](../../examples/probability/performance.md#probability-module-migration)
for replay and allocation checks.
