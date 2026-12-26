# M10.5a3 · Fixed population comparison

Run from the repository root with the locked toolchain.

```sh
cargo run --locked --release -p millrace-frontend --example population
cargo test --locked -p millrace-frontend --test population
```

The [probe](../../crates/millrace-frontend/examples/population.rs) changes
only the count in [Shifts](../language/examples/population.mr). The seed
is 7. A common busy shift enables independent uniform integer overtime.
One scalar start produces a broadcast, one paired command per worker
and a reply to the scalar office. All 1 + 3N deliveries complete in one
tick. There are four causal batches for nonempty families. The office
requires a positive duration. No dummy work is added for zero members.

For each key the scalar reference separately derives the stream addresses
and calculates expected hours using the same pinned random primitives.
Compare both state columns, then require a byte-identical checkpoint after
restore. The small regression tests also compare a one-member family
with an actual singleton program including its trace. They restore a
pending broadcast against a reordered roster, insert an unrelated
owner and key, and check a forged debit leaves balances and trace intact.
The independent [DuckDB and CSV readers](datasets.py) check all 37
deliveries by count and join the two state cells for each of 12 workers.

## Measurements

Medians of three fresh Windows x86-64 release processes, Rust 1.100.1,
system allocator instrumented by stats_alloc. Each process runs counts
in ascending order. The first row includes cold startup effects.
Compile starts at the workspace simulation query with source and job
already loaded. Prepare creates the run and VM. Execution excludes
checkpointing, export and the external comparison. Retention uses
`Required` with no archives or trace.

| Workers | Compile ms | Prepare ms | Execute ms | Save ms | Restore ms | Image bytes |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 1.057 | 0.046 | 0.031 | 0.018 | 0.023 | 128 |
| 1 | 0.503 | 0.006 | 0.021 | 0.004 | 0.004 | 130 |
| 1,000 | 1.327 | 0.018 | 2.687 | 0.012 | 0.032 | 4,128 |
| 10,000 | 10.123 | 0.203 | 28.031 | 0.121 | 0.344 | 40,128 |
| 100,000 | 99.563 | 1.813 | 330.271 | 1.507 | 5.727 | 400,130 |

| Workers | Compile allocated B | Prepare allocated B | Execute allocated B | Execute allocations | Reallocations |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 210,018 | 2,396 | 2,120 | 14 | 1 |
| 1 | 286,041 | 3,532 | 6,940 | 45 | 7 |
| 1,000 | 433,809 | 51,484 | 1,094,548 | 63 | 50 |
| 10,000 | 1,729,809 | 483,484 | 10,556,404 | 69 | 69 |
| 100,000 | 14,689,809 | 4,803,484 | 130,815,076 | 76 | 85 |

Allocated bytes measure cumulative requests. Median process peak working
set observed via Windows PeakWorkingSet64 was 112,381,952 bytes for the
entire sweep including the oracle and restored run. Save allocated one
image. At 100,000 workers restore allocated 8,388,480 bytes.

Every nonempty case has seven dispatch definitions. Each varying
parameter has one column even if multiple handlers read it. Prefix
offsets map member slots to shared actions, account and state layouts.
Run preparation grows by 48 bytes per worker here for two mutable cells.
A route without history demand has no retained inbox. Full history and
archive selection have different costs. Physical identities, visible
recipients, staged messages and conflict tracking still scale with
actual fan-out. The dense four-batch burst exercises queue and staging
memory. This is a fixed-population test. It makes no claim about
multi-day markets, sparse stochastic scheduling or bounded archival
throughput.
