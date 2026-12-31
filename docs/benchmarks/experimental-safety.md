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
The review below adds a stalled-consumer control. The wider [P09 qualification](../design/experimental-safety.md#performance-qualification)
remains open.

## Follow-up exposure measurements

Run the exposure probe above. On the Windows x64 release build, discard
one warm-up and take the median (range) of seven new process launches.
One worker, local temporary filesystem, no affinity, other test activity
on the machine. Times are microseconds. The probe checks the recorded
classification and the journal length.

| Decisions | Reserve | Retry | Conflicting request |
| ---: | ---: | ---: | ---: |
| 32 | 1236 (1039–1324) | 1029 (861–1098) | 1042 (728–1457) |
| 4096 | 1124 (941–1286) | 5759 (5107–7231) | 1242 (1146–1470) |
| 65536 | 2532 (2054–9628) | 5563 (4965–7657) | 3586 (3093–10025) |

With 64 frames of 4096 events each, retry took 7974 (6360–9421)
and cancellation on the ninth poll took 179 (147–532). Neither appended
a frame. Poll before each frame and every 256 records, and retry a
contended lock after a one-millisecond sleep. The cancellation number
includes opening the journal and the scan before the signal. It is
neither a scheduler latency bound nor a measure of a blocked filesystem.

Reserve and conflict requested 17188 bytes, retry and cancellation
8996 bytes. Every operation released all measured allocations. The
grouped path additionally indexes one hash per declared identity.
These measurements exclude that map and network filesystems. Long
history still incurs a serial integrity scan. Timing variation and
background work preclude a throughput comparison with the earlier run.

## Review measurements

Repeated with the review changes to study comparison, fit checking and
scoring. Use the same baseline library, fixtures and compiler as above.
Build the following release harnesses and run their binaries in alternating
order. Run observation twice, once without arguments and once with
`--studies`. Discard the first launch of each pair. The table gives
median (range) over three further launches in milliseconds. Use the
second, edited workspace for calibration and simulation.

```sh
cargo bench --locked --no-run -p millrace --bench research --bench compile -p millrace-host --bench observation --bench north --bench history
```

| Workload | Before | Review |
| --- | ---: | ---: |
| North cold bind | 5.26 (4.71–5.96) | 4.38 (4.06–4.67) |
| North whitespace edit | 2.60 (2.51–2.91) | 2.48 (2.40–2.61) |
| Calibrate | 1.23 (1.04–1.49) | 1.16 (1.11–1.19) |
| Simulate 8,192 | 14.11 (13.76–17.47) | 14.27 (13.66–14.55) |
| Capture 524,288 rows | 13.75 (13.49–16.32) | 13.62 (13.22–17.26) |
| Replay harness, 100,000 pairs | 30.60 (30.54–35.96) | 31.65 (30.93–35.66) |
| Compare 32,768 cases, eight outputs | 69.56 (63.63–70.21) | 70.94 (64.21–73.33) |
| Stalled client, 32,768 | 19.19 (16.04–21.23) | 17.90 (17.39–17.94) |
| Live client, 32,768 | 138.94 (138.64–150.08) | 144.44 (135.50–149.55) |
| Score 65,536 | 4.09 (4.03–5.21) | 3.84 (3.75–4.11) |
| Reject future predictor 65,536 | 3.73 (3.54–4.99) | 4.09 (3.95–4.90) |

Warm North queries allocated zero bytes and had a pooled median of
200 ns on both builds. The fund compilation harness reports median
1,436 ns versus 1,462 ns per call, with the same 2,280 allocated plan
bytes. Scoring and rejection each requested 5,505,024 bytes. The paired
history loop allocated nothing, retained a 480-byte checkpoint and
repeated the same mean after restore. The observation harness requires
the same terminal result for live, stalled, direct and absent consumers.
At width eight the comparison requested 73,488,253 bytes, 64 more than
the baseline. That is cumulative allocation traffic, not resident memory.

These checks include a single stalled consumer. They do not measure
concurrent remote clients, external-provider latency, full IDE sessions,
or the cost of large fitted dependency graphs. The short runs do not
establish an improvement or a regression in throughput.
