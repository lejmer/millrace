# M10.5b · Recurring opportunities

Run from the repository root.

```sh
cargo run --locked --release -p millrace-frontend --example clocks
cargo test --locked -p millrace-frontend --test clocks
cargo test --locked -p millrace --test processes continuous_crossings
```

[The probe](../../crates/millrace-frontend/examples/clocks.rs) varies the
[trader count](../language/examples/arrivals.mr) and inclusive horizon
of [one pinned job](../../examples/dynamics/arrivals.json). It runs
each case twice. Each trader always has a private intensity clock.
Grouped execution uses one elapsed timer for the entire population.
The scalar control uses one timer per member. Both still execute every
handler, draw every mark and deliver every report. The execution time
includes collecting committed envelopes into reusable buffers and hashing
their ordered IDs, causal keys, ticks, batches, routes and integer sizes.
Each pair must match. History and trace retention are disabled.

## Measurements

Medians from three fresh Windows x86-64 release processes using Rust
1.100.1 and the instrumented system allocator. Each cell lists grouped
then scalar. The plan measurement includes projection and compilation on
one workspace, with the grouped variant first. The scalar variant can
reuse frontend work. These are local observations, with possible
contention from concurrent workspace checks.

| Members | End tick | Deliveries each | Plan ms | Execution ms | Checkpoint bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5,000 | 23 | 1.37 / 0.22 | 0.19 / 0.06 | 186 / 186 |
| 1,000 | 5,000 | 17,037 | 0.83 / 0.73 | 27.1 / 26.6 | 34,752 / 56,730 |
| 10,000 | 5,000 | 170,265 | 4.24 / 3.73 | 262.9 / 282.1 | 347,726 / 567,704 |
| 1,000 | 50,000 | 220,627 | 0.86 / 0.64 | 346.4 / 393.2 | 34,620 / 56,598 |
| 100,000 | 100 | 108,819 | 39.84 / 42.32 | 247.3 / 293.6 | 3,123,212 / 5,323,190 |

| Members | End tick | Plan allocated bytes | Execution allocations | Execution allocated bytes |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 5,000 | 184,137 / 97,696 | 34 / 34 | 6,248 / 6,248 |
| 1,000 | 5,000 | 248,073 / 161,632 | 1,221 / 1,874 | 1,281,368 / 1,520,680 |
| 10,000 | 5,000 | 824,073 / 737,632 | 11,762 / 18,458 | 14,312,600 / 17,088,040 |
| 1,000 | 50,000 | 248,073 / 161,632 | 13,331 / 17,667 | 3,752,024 / 4,736,104 |
| 100,000 | 100 | 6,584,073 / 6,497,632 | 15,115 / 48,466 | 82,328,568 / 101,330,728 |

Allocated bytes are cumulative. Median peak working set across the whole
probe was 97.4 MiB. The large case stresses the synchronous opening batch
and only the first 100 ms. At 1,000 traders, extending the horizon tenfold
increased completed work while checkpoint size stayed close to 35 kB
grouped. Pending reports account for small differences. The ordered
deadline index still allocates tree nodes over a long run. A grouped
timer saves cursor storage but does not guarantee a faster run.

## Controls and limits

The [integration tests](../../crates/millrace-frontend/tests/clocks.rs)
compare complete deliveries on replay lists and common jumps. They check
a fixed threshold across a rate change, a parked interval, committed
account changes, sub-tick bursts, fold and gap resolution, cancellation,
post-restore continuation, delay precision and feedback bounds. The
[solver control](../../crates/millrace/tests/processes.rs) ties a
continuous crossing to external and periodic work. A separate DuckDB
read of the default five-second Parquet export found 12 periodic
activations, 36 opportunities and 36 reports, all exactly 25 ticks late
relative to the sending instant. Sizes ranged from one to eight.

The fixed-seed frequency checks are regression controls. They do not
establish statistical calibration for a real market. This probe has
no order book or archive writer. See the [M10.5c controls](trade-archive.md) for
outstanding exposure and archive growth.
