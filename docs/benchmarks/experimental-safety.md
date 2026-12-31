# M10.9 experimental safety measurements

The [audit](../reviews/m109.md) identifies the covered boundaries.
Windows x64, MSVC Rust 1.100.1, Intel family 6 model 198, 24 logical
processors. One worker, system allocator, release profile, no affinity.
Run from the root.

```sh
cargo bench --locked -p millrace --bench research
cargo bench --locked -p millrace-host --bench exposure
cargo build --locked --release -p millrace-cli
python -B docs/benchmarks/sundvik.py target/release/millrace.exe
```

## Matched research workloads

Rebuilt the [M8 harness](m8.md) with the affected library sources from
`964cbc92` and with M10.9a–j. The same fixture and allocator counters
are compiled into both binaries. Alternate launch order. Discard one
warmup each and report median microseconds (range) across seven launches.
The byte column gives requested bytes, including reallocations. Allocation
counts, reallocation counts and requested bytes matched on both builds.

| Phase | N | Before | After | Calls + reallocations | Bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Prepare arms | 128 | 118 (97–176) | 105 (96–132) | 1136 + 4 | 124745 |
| Execute comparisons | 128 | 1414 (1210–2519) | 1394 (1185–1771) | 9805 + 521 | 1639270 |
| Build register | 8192 | 804 (697–940) | 798 (618–879) | 8 + 11 | 328867 |
| 1024 lookups | 8192 | 49 (41–58) | 49 (39–72) | 0 + 0 | 0 |
| Support search | 512 | 1633 (1513–1909) | 1544 (1447–1628) | 3 + 14 | 20480 |
| Restore grid | 128 | 529 (454–669) | 533 (506–571) | 5 + 0 | 12304 |
| Score | 65536 | 3874 (3584–4594) | 3863 (3781–4111) | 4 + 26 | 5505024 |
| Reject future predictor | 65536 | 3729 (3481–4304) | 3656 (3552–3999) | 4 + 26 | 5505024 |

All ranges overlap. The arm harness uses a unit kernel. It measures the
switch and replay work without pricing a third-party kernel rebuild.

## Exposure history

The new [probe](../../crates/millrace-host/benches/exposure.rs) isolates
the reservation from scoring. Pass criteria are under 32 KiB requested
per operation, zero net heap growth, one 81 + 8N byte frame per distinct
request and no extra frame on replay. Same seven-run protocol, local
temporary filesystem. Times include acquisition and synchronous writes.

| N | First reservation µs | Exact retry µs | Conflicting request µs |
| ---: | ---: | ---: | ---: |
| 32 | 1677 (1203–2466) | 601 (513–881) | 998 (837–1564) |
| 4096 | 1242 (1142–1691) | 4906 (3727–6331) | 1248 (1126–1998) |
| 65536 | 2517 (2051–2777) | 4588 (4221–5267) | 2924 (2587–3278) |

First and conflicting writes requested 17188 bytes in five allocations
and two reallocations. Retry requested 8996 in four and two. No growth
with rows. Long histories still cost a serial scan per attempt. These
numbers cover one prior request and exclude network filesystems.

## Annual replay

Run the [Sundvik](sundvik.md) seed 17, group 0 workload. The warmup and
three repeats matched SHA-256 for each of the 21 Parquet tables.
January used 7562 accepted steps and 1334369 bytes, median 0.359 s
(0.334–0.387) and 35.8–36.12 MiB sampled peak. The full year used 109943
steps and 3051342 bytes, median 2.647 s (2.598–2.650) and 45.3–45.42 MiB.
These end-to-end runs include startup and export. The 25 ms sampling
interval can miss short peaks.

These controls do not measure editor tail latency, client backpressure,
third-party providers, multi-worker fault recovery or sustained contention.
Those rows of [P09 qualification](../design/experimental-safety.md#performance-qualification)
remain open.
