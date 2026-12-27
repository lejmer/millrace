# M10.5e · Cost of committed series

[Design](../design/series.md) · [Probe](../../crates/millrace/benches/dynamics/periods.rs) · [Examples](../../examples/README.md#export-daily-series)

## Matched release control

```powershell
$env:MILLRACE_BENCH_SERIES = "1"
cargo bench --locked -p millrace --bench dynamics
```

This first baseline extends 4ec188d. The same binary advances the same
plan with the reader disabled and enabled. A single self-scheduled
integer signal arrives every tick. No random drivers, retained trace
or archive. Opening cash is account index modulo 16. The four requests
are a balance, last publication, delivery count and exact histogram
every ten ticks. The consumer checks counts and histogram mass and
passes each sample through a compiler barrier. At every horizon the
economic checkpoints agree byte for byte.

Windows x64, Intel family 6 model 198, 24 logical processors, one worker,
Rust 1.100.1 MSVC, bench profile with stats_alloc. Run the built executable
once to warm up, then collect 25 fresh processes in fixed workload order.
Each run warms its buffers for ten ticks before timing 100, 10,000 or
100,000 additional ticks. Whole-loop p95 is observation 24 of 25.
The table reports 100,000 ticks in milliseconds. Live bytes are net
requested heap for run, stream and batch before teardown. Rows include
the warm-up period.

| Accounts | Reader | Median | Range | p95 | Rows | Live bytes |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 2 | off | 28.05 | 26.77–34.50 | 32.31 | – | – |
| 2 | on | 33.07 | 31.17–36.93 | 36.62 | 50,005 | 3,148 |
| 4,096 | off | 27.83 | 26.16–31.41 | 31.13 | – | – |
| 4,096 | on | 41.85 | 38.18–49.62 | 47.66 | 190,019 | 101,388 |

All three measured horizons had the same live bytes within each account
count. The warmed sampling loops made zero allocations and reallocations.
Peak process working set across both sizes and all phases was 5.94 MiB
(Windows peak working set counter). This does not isolate peak phase RSS.

| Phase | Median µs, 2 / 4,096 accounts | Allocations + reallocations | Requested bytes |
| --- | ---: | ---: | ---: |
| Economic compilation | 84.3 / 379.7 | 11 + 3 / 691 + 3 | 584 / 80,520 |
| Bind requests | 8.5 / 3.8 | 5 + 0 each | 511 each |
| Initialise stream and batch | 0.5 / 0.5 | 1 + 0 each | 448 each |
| Drop run, stream and batch | 3.9 / 19.1 | 0 each | 0 each |

The bound plan indexes subscribers by account and route. Work follows
committed records and subscribers, with one accumulator per request,
counts per activated kernel and scratch sized to the largest distribution.
The last sorted distribution is reusable until a successful payment or
market effect invalidates it. A rebuild takes O(n log n) worst case and
each close scans n values. Member output is linear. Output rows and
history never accumulate in the reducer. This static balance probe does
not measure frequent re-sorts, encoding, host replay latency, per-event
tails or peak transient memory during failed work.

## Acceptance checks

- [Two ten-year arms and a refused payment](../../crates/millrace-frontend/tests/series.rs)
  compare every close, flow and histogram against an independent ledger
  reconstructed from full records. A 37-tick grid over the funding model
  preserves the unsampled numerical checkpoint. The release Parquet run
  yielded 21,900 rows. DuckDB verified 1,000 minor units at all 3,650 closes.
- [Reducer checks](../../crates/millrace/tests/series.rs) cover revisions,
  expiry, ambiguity, a disconnected writer, denied reads and corrupted
  restart data. [Mandates](../../crates/millrace/tests/institutions.rs)
  enter and retire within a period. Same-tick handlers close only after
  their final batch. Twelve workers retain twelve distinct identities.
- [Dataset tests](../../crates/millrace-cli/tests/datasets.rs) use a
  one-row buffer and resume a partial day into byte-identical CSV.
  [Host tests](../../crates/millrace-host/tests/protocol.rs) split 300
  bins into pages of 256 and 44, reject a stale continuation and enforce
  run grants. [Python acceptance](../../clients/python/acceptance.py)
  compares replay across a pending topology edit and a branch.
