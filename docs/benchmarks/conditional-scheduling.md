# M2.2.1c conditional scheduling

A million declared notices now require **127,000 private index bytes**
per run. The old heap and two publication vectors reserved 288,000,000
bytes. One million serial payments and their notices took 46.7 ms to
drain, down from 82.7 ms. The trade-off is more work during lowering,
especially for unordered bursts, and a fixed bitmap even on idle runs.

## Reproduction

Compare [M2.2.1b](https://github.com/lejmer/millrace/commit/a19e528b5a21f12cb6973d5956e058c194a82cfb)
with the revision containing this note. Use this revision's
[storage probe](../../crates/millrace/benches/storage.rs) on both.
For the earlier slice API use `black_box(*notice)` in both timed loops.
Every pass consumes the same full delivery values. The previous
[storage comparison](compact-settlement.md) only timed reading lengths.

```sh
cargo bench --locked -p millrace --bench storage
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored --nocapture
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench schedule
```

Intel Core Ultra 9 275HX, Windows x86-64 MSVC, Rust 1.100.1, optimised
builds, one worker. Cargo used a local source override for the locked
stats_alloc 0.1.10. No drivers or randomness. Drain the finite schedule
through u64::MAX. Each mode gets one warm-up and seven timed fresh runs.
Report medians with observed minima and maxima for the large drains.
Setup and drain are separate. Retry stages every instant, reads its
notices, abandons the attempt, stages again and commits. A dash means
there are no deliveries to retry in the timed notice sweep. The separate
correctness pass abandons and retries every instant in every case.

All 42 configurations passed the checks for sequence, delivery order,
occurrence and delivery IDs, claim payloads, actual payment and delivery
instants, outcome status, pending depth, batch width, cash and outstanding
claims. Staging, reads, aborts, retry and publication had zero allocator
traffic. Teardown balanced setup bytes. Integration tests add authority,
partial reads, forgotten attempts, same-second batches, failed postings,
new issues before the old successor and isolated runs. This verifies
deterministic re-execution. Durable checkpoint replay belongs to M2.3.

## One million claims

Plain pays one unit at 2i. Sparse adds a notice at 2i + 1 for every
hundredth claim. Serial does so for all claims and Shuffled permutes
their IDs. Backlog issues all notices before the first delivery, then
delivers one per second. Burst delivers all at 2N. Permuted uses the same
burst with delivery and occurrence IDs offset by 7919i modulo N. Gaps
requests only the first and last claims, both due for notification at 2N.
Refused starts without cash. Wide pays all at once to one account and
Scatter uses distinct payees. Dormant and Unissued have no requests,
with zero and N routes respectively.

Times in ms unless marked. Arrows run from M2.2.1b to M2.2.1c.
Gaps is near timer resolution. The skip bound comes from the index
structure. The sub-microsecond timings alone cannot establish it.

| Case | Previous drain | New drain | Retry median |
| --- | ---: | ---: | ---: |
| Plain | 29.29 (28.22–33.07) | 23.09 (22.58–24.02) | — |
| Sparse | 28.69 (28.61–29.62) | 23.29 (22.79–25.37) | 48.53 → 39.86 |
| Serial | 82.67 (80.22–84.59) | 46.70 (46.34–46.90) | 134.71 → 86.92 |
| Shuffled | 77.91 (76.85–87.97) | 47.66 (46.57–52.95) | 133.34 → 88.74 |
| Backlog | 307.16 (298.48–313.60) | 49.47 (49.01–54.48) | 443.40 → 94.05 |
| Burst | 440.17 (424.87–466.53) | 40.30 (37.98–43.63) | 668.02 → 73.21 |
| Permuted | 630.42 (615.40–663.48) | 94.62 (90.99–101.16) | 826.46 → 143.54 |
| Gaps | 0.60 µs (0.40 µs–0.70 µs) | 0.30 µs (0.20 µs–0.50 µs) | 0.60 µs → 0.40 µs |
| Refused | 24.30 (24.11–24.76) | 18.75 (18.49–21.29) | — |
| Wide | 30.04 (28.88–33.71) | 28.08 (26.50–35.45) | — |
| Scatter | 52.59 (46.43–56.12) | 45.18 (43.84–45.69) | — |

Validation and lowering are single observations in ms. Setup is median
µs per run. Private bytes are live allocator requests, including unused
capacity. The handle itself grew from 376 to 400 bytes.

| Case | Validation | Lowering | Setup | Private bytes |
| --- | ---: | ---: | ---: | ---: |
| Dormant | 18.2 → 20.2 | 25.5 → 28.2 | 791.6 → 797.5 | 4,000,016 → 4,000,016 |
| Unissued | 23.0 → 26.4 | 33.1 → 46.5 | 783.5 → 860.8 | 292,000,016 → 4,127,016 |
| Plain | 153.4 → 161.0 | 114.8 → 114.5 | 710.2 → 773.2 | 4,000,120 → 4,000,120 |
| Sparse | 150.1 → 152.8 | 116.3 → 108.8 | 809.7 → 756.8 | 6,880,120 → 4,001,408 |
| Serial | 190.2 → 194.9 | 116.7 → 130.1 | 840.3 → 764.5 | 292,000,120 → 4,127,120 |
| Shuffled | 316.4 → 283.2 | 123.3 → 129.1 | 734.4 → 818.3 | 292,000,120 → 4,127,120 |
| Backlog | 212.2 → 197.0 | 126.5 → 131.2 | 816.1 → 758.6 | 292,000,120 → 4,127,120 |
| Burst | 210.1 → 201.5 | 116.9 → 132.4 | 807.4 → 794.9 | 292,000,120 → 4,127,120 |
| Permuted | 302.9 → 272.0 | 127.2 → 185.7 | 800.1 → 803.8 | 292,000,120 → 4,127,120 |
| Gaps | 25.7 → 24.8 | 33.6 → 42.6 | 777.4 → 737.5 | 292,000,120 → 4,127,120 |
| Refused | 206.3 → 195.0 | 119.6 → 132.1 | 736.6 → 805.5 | 292,000,120 → 4,127,120 |
| Wide | 156.4 → 144.9 | 117.8 → 110.0 | 820.1 → 813.1 | 108,000,016 → 108,000,016 |
| Scatter | 309.1 → 307.8 | 250.5 → 246.7 | 2979.5 → 2904.9 | 116,000,008 → 116,000,008 |

The shared plan retains the same 48-byte route rows. The reverse claim
slot fits beside the batch index. Serial, Backlog, Burst and Permuted
retain 200,000,032 plan bytes and a separate 16-byte opening binding.
Serial compilation requested 336,000,064 bytes in ten allocations on
each revision. Permuted requested 352,000,064 in eleven. Both used zero
reallocations. Run construction dropped from nine to seven allocations
with requests and notices, and from five to three for Unissued. With no
routes the index allocates nothing.

Peak process working set sampled via PeakWorkingSet64 every 10 ms was
729,640,960 → 729,436,160 bytes. Whole benchmark process CPU time was
53.27 → 19.81 s including building models and all untimed checks. Process
peak includes live input and compilation. Reserved pages need not be
resident. The per-run savings do not imply a comparable drop in process
peak. No per-phase resident high-water mark was collected.

## Scaling and sharing

Single-run median drain in µs. The small Wide difference is 0.4 µs for
the whole simultaneous batch and reverses at the two larger sizes.

| Case | 1,000 claims | 100,000 claims |
| --- | ---: | ---: |
| Plain | 32.7 → 23.4 | 3403.6 → 2274.6 |
| Sparse | 35.2 → 26.3 | 3030 → 2359.2 |
| Serial | 81.1 → 46.4 | 8225.1 → 4789.6 |
| Shuffled | 76 → 45.4 | 7963.4 → 4693.7 |
| Backlog | 185.4 → 52.4 | 23839.7 → 4891.9 |
| Burst | 198.5 → 35.3 | 27060.4 → 3173.1 |
| Permuted | 210.1 → 31.2 | 34393.6 → 5236.7 |
| Gaps | 0.2 → 0.1 | 0.5 → 0.5 |
| Refused | 40.5 → 18.9 | 2554.1 → 2156.7 |
| Wide | 20.6 → 21 | 2519.9 → 2324.9 |
| Scatter | 27.2 → 25.7 | 4687.8 → 3970.9 |

Eight live runs sharing one plan and opening binding at 100,000 claims.
One worker advances the runs in turn. Times in ms for all eight.

| Case | Total private bytes | Drain | Retry |
| --- | ---: | ---: | ---: |
| Plain | 3200960 → 3200960 | 25.60 → 16.60 | — |
| Serial | 233600960 → 3302656 | 65.80 → 35.88 | 110.18 → 66.77 |
| Backlog | 233600960 → 3302656 | 333.92 → 38.05 | 388.91 → 68.08 |

The separate settlement probe with one million accounts and two hot
accounts measured 30.96 → 23.63 ns per payment and 52.05 → 42.77 ns
with retry. Its run retained 8,004,200 bytes on both revisions. The
external calendar probe at depth 100,000 measured 8.02 → 2.57 ns per
batch for full drains at width one and 54.94 → 55.78 ns at width 32.
The latter ranges overlap (54.81–55.81 and 55.46–56.70). Both probes
passed their zero-traffic checks.

## Why use the bitmap?

The [isolated comparison](../../crates/millrace-runtime/src/settlement/issued.rs)
inserts Q distinct u32 slots in strided order across one million possible
routes, then drains in order and checks every slot. It includes index
creation, excludes teardown and uses the same warm-up and repetitions.
The sparse min-heap receives the exact future peak as capacity and
consumes entries destructively. It gets no charge for preserving a
staged publication. Times in µs.

| Q | Heap bytes | Bitmap bytes | Heap median (range) | Bitmap median (range) |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 127,000 | <0.1 (0–0.1) | 1.9 (1.8–2.0) |
| 2 | 8 | 127,000 | <0.1 (0–0.1) | 1.8 (1.8–1.9) |
| 10,000 | 40,000 | 127,000 | 203.3 (193.9–234.1) | 70.9 (70.7–71.6) |
| 100,000 | 400,000 | 127,000 | 3,026 (2,562–3,758) | 463 (426–603) |
| 1,000,000 | 4,000,000 | 127,000 | 37,888 (36,262–44,229) | 3,206 (3,096–4,013) |

With a proven peak below 31,750 slots the heap uses fewer index bytes.
The current model permits all H routes to fire and does not provide
that bound in general. One fixed bitmap supports zero-growth publication
and repeated reads without popping and restoring a heap. Revisit sparse
storage if experiments retain many mostly idle branches.

## Cost and decision

[Lowering](../../crates/millrace-lowering/src/ledger.rs) sorts H routes
in place in O(H log(H + 1)) worst-case work and validates both directions
of the mapping in linear time. Permuted adds about 59 ms to lowering
at one million claims. Even Unissued adds 13 ms. This cost occurs once
per plan revision and is real for single-use or inactive plans. Reading
permuted claim and calendar slots also has poorer locality than the
ordered burst. Keep the shared order to avoid repeated per-run sorting.

[Selection and publication](../design/storage.md#conditional-routes-in-m221c)
use a cached minimum and count. Issuing and successor search take at
most six bitmap levels each. Stage visits D issued deliveries plus at
most one future slot. Commit handles P accepted payments and advances
the batch record index. Abort is constant time. For a span of S declared
routes, isolating a single destination takes constant work when it covers
the span. Otherwise allow O(log(S + 1) + K) for bounds and counting K
matching issued slots, then O(K) to read them. Each delivery is produced
by value. No message slices are materialised for the batch.

An initial version slowed ordinary transfers to 35 ms per million.
Switching between records instead of swapping their contents, skipping
empty reconciliation and inlining the stage and commit boundaries removed
that regression. In the last comparison before those final hot-path
edits, Plain took 30.23 ms and Refused took 29.65 ms. These measurements
include compiler and call-site effects. The gains cannot all be attributed
to the bitmap.
