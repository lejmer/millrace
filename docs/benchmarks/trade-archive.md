# M10.5c · Settlement history at fixed exposure

[Archive contract](../design/trade-archive.md) · [Earlier market measurement](circulation.md)

## Reproduction

```sh
cargo build --locked --release -p millrace-cli
python -B docs/benchmarks/circulation.py
cargo bench --locked -p millrace --bench market
```

Measured on Windows x86-64, Intel family 6 model 198, 24 logical CPUs,
Rust 1.100.1, one serial worker. Both retention modes have the same
inputs, deterministic orders, settlement rules and zero random draws.
The CLI and Rust controls are distinct workloads. Each compares full
trade retention to an external archive with the diagnostic trace off.

## Fund control

The [circulation probe](circulation.py) keeps two orders pending and
zero unsettled trades at each cut. The fund starts with 30 million
minor units. Each fill costs 2,400 and incurs a fee of 5. For each
horizon the probe checks all IDs by array order, the price, quantity,
both times, balances and pending count. Full and archived JSON are
byte-identical. Restart at the last cut and replay from the first cut
both reproduce it without extending the segment.

| Settled | Ordinary checkpoint B | External checkpoint B | Segment B | JSON B |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 271 | 289 | 193 | 2,908 |
| 100 | 2,721 | 309 | 16,132 | 21,509 |
| 10,000 | 300,325 | 335 | 1,610,032 | 1,939,422 |

For a separate export, resume the 10,000-trade control from its
`start.mrc` with `--tables trades,trade_events` and the default Parquet
writer. DuckDB 2.0.1 found 10,000 unique trade IDs. All 10,000 fills
and 10,000 settlement events joined to those rows. Total consideration
was 24,000,000 minor units and total fees were 50,000. No fill or
settlement time differed from the schedule.

The segment uses 32 header bytes and 161 bytes per settled trade. This
excludes filesystem overhead and the separate initial checkpoint.
The bounded image varies with the encoded magnitudes of IDs, times,
balances and counters. The ordinary images and reports at all three
cuts also matched those generated with the release CLI at `83354d8`.
The same script verified 7,300 payments per arm and exact cash replay.
At 1, 10 and 100 years the compact cash images were 192, 192 and 200 B.

For 10,000 trades, run the generated fund job to tick 100,000 with
`-q --save`, with and without `--trade-archive`. Capture stdout. After
one warm-up pair, alternate process order for five more pairs. Sample
process peak working set every 2 ms. Median ordinary peak was 10.37 MB
(10.23–10.60), external 7.69 MB (7.67–8.95). Median wall time including
startup, compilation, execution, save and preview was 79 ms (70–83)
and 125 ms (117–129) respectively. This includes the external run's
initial recovery image.

## One outstanding fill

The [Rust probe](../../crates/millrace/benches/market/retention.rs)
uses two self-scheduling orders ten ticks apart, one share at 100,
a fee of 1, two ticks to settlement and collateral of 10. It stops
one tick into each new period with one open obligation, three pending
deliveries and the same plan. After exact checkpoint round trip it
settles that last fill and compares each complete trade to the full
run. The plan is compiled once. Use one warm-up and five further fresh
invocations of the release benchmark executable. Values below are medians.
The instrumented system allocator counts net heap bytes for the run
after initialization and execution, excluding plan, checkpoint, file
cache and the comparison fixture.

| Settled | Full heap B | External heap B | Full image B | External image B | Full restore µs | External restore µs |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5,744 | 7,112 | 297 | 320 | 27 | 577 |
| 100 | 20,624 | 7,112 | 2,355 | 344 | 18 | 483 |
| 10,000 | 1,971,344 | 7,112 | 260,371 | 388 | 1,129 | 370 |

The in-memory Rust plan took 82 µs (73–131) to compile. At 10,000
settlements the ordinary advance requested 1,970,344 bytes in 29
allocations and 26 reallocations. External advance requested 5,664
bytes in 30 allocations and two reallocations at **each** size.
No allocation per completed trade was observed in this workload.

| Phase at 10,000 settled | Full µs (range) | External µs (range) |
| --- | ---: | ---: |
| Initialize | 6 (5–6) | 1,878 (1,442–2,066) |
| Advance | 16,105 (15,514–18,253) | 37,213 (35,679–38,360) |
| Encode checkpoint, including external sync | 417 (403–463) | 7,847 (7,258–10,374) |
| Drop run | 182 (176–195) | 94 (86–101) |
| Restore | 1,129 (1,098–1,250) | 370 (347–405) |
| Check all rows after final settlement | 60 (54–67) | 7,296 (6,313–9,120) |

The storage tradeoff is measurable. Appending and verifying external
evidence takes more time. Restart checks one tail per venue and the live
obligations. A full history scan visits every row and merges venue
streams with a heap. The measurements do not isolate disk cache,
interactive latency percentiles, multi-writer throughput or scaling
with venue count. Declared inbox history, population turnover, large
simultaneous clearings, edits and custom memory need separate budgets.

[Regression tests](../../crates/millrace-cli/tests/trade_archive.rs)
cover divergent suffix rollback, a deferred payment, one stalled reader,
two venues settling in reverse order, missing and corrupt evidence and
restart before and after each settlement. The [writer test](../../crates/millrace-runtime/src/dynamics/archive/segment.rs)
forces a short write at every byte boundary of a record. The
[dataset control](../../crates/millrace-cli/tests/market_dataset.rs)
compares exported table digests with one-row batches across retention modes.
