# M2.5e explanation cost

## Method

Compare [M2.5d](https://github.com/lejmer/millrace/commit/ac7412e148aa73c4d96ff29dcdf0a8298e6d5165)
and the revision introducing this note. Build with the pinned Rust
1.100.1 MSVC toolchain on Windows x86-64, Intel Core Ultra 9 275HX.
Use release binaries, one worker, affinity mask 4 and the locked
stats_alloc 0.1.10 from a local source override. Run each executable
separately after `--no-run`. Poll PeakWorkingSet64 at 10 ms intervals
including construction. Wall time includes allocator instrumentation.
The inputs are deterministic. No random drivers or file I/O enter
the measured operations. Background load and cache state varied.

```sh
cargo bench --locked -p millrace --bench allocations
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench storage -- comparisons
cargo bench --locked -p millrace --bench storage
```

Report ranges of two process medians, seven samples per process after
warm-up. The notice issuance probe uses four processes per revision
after repeating both sides to check a short-run outlier. Construction is separate from comparison. Run the new
`comparisons` mode on both revisions by copying only the [storage
harness](../../crates/millrace/benches/storage.rs) and [checkpoint
probe](../../crates/millrace/benches/storage/checkpoints.rs) into the
baseline checkout. The other baseline probes use the original sources.
These are serial throughput measurements. They leave tail latency,
concurrent observers and parallel replay open.

## One numerical decision

The [probe](../../crates/millrace/tests/reference/allocations.rs)
prepares the fund VM once at width 256, publishes the same three
instances in both runs and changes shares per lot from one to two.
After publication, alternate 1,000 pairs of independent `explain` calls
with 1,000 controlled comparisons per sample. Include release of the
owned evidence. Both paths reconstruct and verify all three roots.
The probe checks equality of both decisions and allocator traffic.

| Case | Two explanations (ns) | Controlled comparison (ns) |
| --- | ---: | ---: |
| 0.40% open | 2750–2764 | 2949–2953 |
| 0.40% closed | 2311–2315 | 2513–2526 |
| 0.50% open | 2702–2736 | 2906–2932 |

Both paths allocated 7,152 bytes in 12 calls, releasing 1,584 bytes
during construction and retaining 5,568 bytes for the two decisions.
Asking the order-presence question 128 times after comparison caused
zero allocator traffic. Whole-process peak was 313.05–313.17 MB.
That includes an unrelated million-row capacity probe and cannot
estimate per-pair memory.

For I input uses and C frozen columns, checking held-fixed values
costs O(I log(C + 1) + I) with binary column lookup. Different plans
also require a linear definition and origin check. The two
[verified explanations](../design/results.md#comparing-one-premise-in-m25e)
use the existing dense evaluation tables and realised traces. Merging
their ordered steps takes linear time in selected definitions, constant
extra space and no per-expression index. Each further observable scans
the selected roots at most once per side. The assignment and effect
fields occupy fixed inline storage. No per-population trace is added.

## Notice issuance

[Backlog](../../crates/millrace/benches/storage/checkpoints.rs) pays
one claim per commit and stops with every notice pending. Refused
uses the same request count and issues nothing. Compile two plans
independently, bind equal openings and run both prefixes outside the
timer. Require identical checkpoint bytes and the expected pending
count. Alternate comparing a history with itself and comparing the
independently planned histories. Each comparison reconstructs two
workers and must find no difference. Both prefixes had zero hot
allocation traffic.

| Case | M2.5d shared | M2.5e shared | M2.5d separate | M2.5e separate |
| --- | ---: | ---: | ---: | ---: |
| 1,000 paid (µs) | 111.4–153.3 | 116.5–281.9 | 116.1–156.7 | 123.0–313.7 |
| 1,000 refused (µs) | 100.4–133.8 | 98.4–246.8 | 110.5–143.5 | 102.6–257.5 |
| 100,000 paid (ms) | 11.85–15.09 | 11.46–13.33 | 12.19–15.53 | 12.73–14.80 |
| 100,000 refused (ms) | 10.01–13.38 | 9.75–13.14 | 10.80–14.61 | 10.24–13.64 |

Both modes used 12 allocations, 8,372 bytes at 1,000 and 825,524
bytes at 100,000, all released on return. Whole-process peaks were
93.70–93.72 MB on M2.5d and 93.69–93.70 MB on M2.5e. The extra check
is one optional route per side per paid use when plans differ. Equal
payments under a shared plan imply equal routes. There is no traversal
of earlier pending work. The [notice tests](../../crates/millrace/tests/funding/notice.rs)
cover moved routes, failed settlement, abandonment, recovery and readers.

## Replay and ordinary controls

The [deadline probe](../../crates/millrace/benches/deadlines/checkpoints.rs)
compares a restored run to its parent, with a sale halfway through,
one notice and one numerical activation per deadline. The inbox query
checks only the policy's notice address. Both comparisons still replay
the full history. They allocate and release 2,092 bytes in 52 calls
each on M2.5e at every tested length. Checkpoint bytes must match.

| Phase | M2.5d | M2.5e |
| --- | ---: | ---: |
| Compare 10 (µs) | 5.90–7.10 | 5.90–6.10 |
| Compare 1,000 (µs) | 284.90–345.90 | 296.60–302.60 |
| Bind 100,000 (ms, once per process) | 1.93–2.78 | 1.95–2.10 |
| Record 100,000 (ns/check) | 118.93–141.44 | 127.75–132.21 |
| Rebuild 100,000 (ms) | 10.86–12.32 | 11.42–12.07 |
| Compare 100,000 (ms) | 29.11–37.77 | 30.09–32.44 |
| Inbox 100,000 (ms) | unavailable | 21.58–23.57 |

Inbox medians at 10 and 1,000 were 4.90–5.10 and 207.80–209.60 µs.
Recording remained allocation-free after setup. Process peaks were
44.15–44.64 MB and 44.14 MB.

The [ordinary controls](throughput.md#ordinary-settlement) use one
million claims without replay or comparisons. Times are in ms.

| Case | M2.5d drain | M2.5e drain | M2.5d retry | M2.5e retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 26.71–30.86 | 26.33–29.23 | 43.30–49.46 | 43.26–49.07 |
| Refused | 22.58–29.01 | 18.85–22.70 | 31.12–32.31 | 30.67–31.64 |
| Serial | 54.23–54.64 | 51.16–52.79 | 97.32–104.81 | 93.00–102.41 |
| Permuted | 79.85–82.09 | 79.31–79.83 | 160.03–176.55 | 150.78–153.17 |
| Wide | 10.63–11.70 | 11.41–11.96 | 14.14–17.42 | 15.78–16.76 |

All 57 configurations matched in live bytes and worker setup allocation
statistics. Process peaks were 730.48–730.91 MB and 730.37 MB.

## P09 decision

Keep on-demand reconstruction. In this fund the additional background
and path checks cost about 0.2 µs per inspected pair over two standalone
explanations, with identical heap traffic. At 100,000 paid uses, the
median of process medians for independently compiled plans went from
13.26 to 13.33 ms. The M2.5e shared-plan control took 11.97 ms. The
1.36 ms difference within M2.5e includes traversal of two sets of
tables as well as checking issuance. The ranges overlap.

At 1,000 the first M2.5e process slowed markedly for both paid and
refused work, including the shared case where the new route check is
skipped. Two additional runs in reversed order put independently
planned paid comparisons at 123.0 and 145.4 µs, within the baseline
range. The outlier remains in the table. These observations
cannot establish a general slowdown or speedup. They support retaining
the constant work per payment and unchanged worker footprint. Full
prefix reconstruction remains the cost to assess in M2.5f.
