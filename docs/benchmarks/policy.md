# M2.5d advance policies and scheduling

The [funding probe](../../crates/millrace/benches/funding.rs) measures
the existing notice policy against [M2.5c](https://github.com/lejmer/millrace/commit/a4891db9276a887fa19980f602b50e63e5832510).
It also runs a second policy with the same requests, approvals, refusals,
numerical check, ordinary sale and notice. The policy may read the
buyer's cash and tests whether it exceeds each offer. The buyer holds
SEK 80 until the sale, after all SEK 40 offers. The [regression cases](../../crates/millrace/tests/funding/policy.rs)
also move the offer across the sale, where the guard changes its answer.

## Method

```sh
cargo bench --locked -p millrace --bench funding
cargo bench --locked -p millrace --bench funding -- --balance
cargo bench --locked -p millrace --bench storage
```

Run the second command only on M2.5d. Windows x86-64 MSVC, Intel Core
Ultra 9 275HX, Rust 1.100.1, optimised builds, one worker. The locked
stats_alloc 0.1.10 came from a local source override. Build with
`--no-run` and start the binaries individually with affinity mask 4.
Sample PeakWorkingSet64 every 10 ms from launch, including fixture
construction. Timings are elapsed wall time with allocator instrumentation.
No random drivers, disk access or host edits enter the timed runs.
Background activity and cache state were uncontrolled.

Tables show the median and range across processes. Setup through context
creation ran once per process. Other phases use each process's median of
seven samples after one warm-up. Four processes per notice revision,
three for balance. The first two baseline processes bracketed the first
implementation. The final notice runs were interleaved with two more
baseline processes and the comparison runs. The ordinary controls used
two processes per revision. These probes measure throughput on one machine.
They leave tail latency and parallel scaling open.

## Funding

Each process covers one offer and both 1,000 and 100,000 offers. Serial
offers arrive two batches apart. Wide offers arrive together. Each
successful request adds the full principal and credits the same fund.
Every second lender has insufficient cash. The probe checks 50,000
approvals in 100,000 requests, the fund's closing balance, SEK 40
shortfall, one ordinary payment and one notice. The prefix ends after
the first offer batch, with one or 100,000 requests pending. Capture
writes a 144-byte checkpoint. Restore replays that prefix. The suffix
drains through the last notice. Retry abandons each suffix batch once
and stages it again. Final checkpoint bytes match within each run pair
and the replay comparison finds no divergence.

Times at 100,000 offers are in ms except where marked. Construction
rows use serial offers. The wide prefix includes all guard evaluations.
The wide suffix includes their approvals and refusals.

| Phase | M2.5c notice | M2.5d notice | M2.5d balance |
| --- | ---: | ---: | ---: |
| Validation | 31.15 (30.58–32.15) | 32.61 (31.19–35.07) | 33.10 (32.24–34.72) |
| Lowering | 18.60 (18.55–18.84) | 19.39 (19.14–19.61) | 22.79 (20.22–22.99) |
| Opening | 0.84 (0.82–0.88) | 0.85 (0.84–0.87) | 0.88 (0.84–0.89) |
| Context | 4.73 (4.60–5.21) | 5.01 (4.87–5.34) | 5.19 (5.00–5.64) |
| Serial start (µs) | 140.35 (136.50–147.00) | 142.55 (135.70–160.80) | 153.90 (143.00–178.30) |
| Serial capture (µs) | 253.00 (247.00–258.50) | 260.65 (248.90–277.20) | 252.20 (248.20–261.60) |
| Serial restore | 0.39 (0.37–0.39) | 0.39 (0.37–0.40) | 0.38 (0.37–0.42) |
| Serial suffix | 7.79 (7.68–7.94) | 7.67 (7.52–8.11) | 7.78 (7.70–8.36) |
| Serial retry | 11.60 (11.35–12.09) | 11.78 (11.69–11.93) | 12.18 (11.69–12.83) |
| Wide prefix (µs) | 509.70 (354.10–589.80) | 548.75 (364.30–584.60) | 572.10 (525.50–794.90) |
| Wide capture | 2.01 (2.00–2.07) | 2.05 (2.01–2.32) | 2.23 (2.01–2.26) |
| Wide restore | 2.72 (2.61–2.80) | 2.72 (2.60–3.15) | 2.97 (2.75–3.30) |
| Wide suffix | 1.82 (1.74–1.94) | 1.77 (1.69–2.01) | 1.92 (1.64–2.20) |
| Wide retry | 2.51 (2.37–2.69) | 2.78 (2.50–2.91) | 2.83 (2.47–3.54) |

At 1,000 offers the serial suffix medians were 81.0, 79.7 and 81.0 µs
in the same order. Wide medians were 18.15, 16.00 and 15.80 µs.

## Memory and work

For F offers, validation and lowering retain the existing sorts and
lookups. A comparison adds at most two account lookups per pass, each
logarithmic in account count. Guard evaluation uses at most two direct
reads per due offer. A rejected or abandoned guard needs no private
storage. The [successor lists](../design/storage.md#scheduled-advances-in-m24)
still scale with the widest offer batch.

On this target `size_of` for `AdvanceIr` grew from 56 to 88 bytes
and `AdvancePlan` from 48 to 56. The authored map is released before
execution in this probe. At 100,000 offers the shared plan grew from
18,000,448 to 18,800,448 bytes. The balance fixture adds one eight-byte
reader. Validation allocated 21,600,352 bytes in ten calls. Lowering
used ten calls and 18,800,472, 19,600,472 and 19,600,480 bytes respectively.
Whole-process peaks rose from 73.12–73.67 MB to 80.35–80.36 MB including
the authoring map, temporaries and allocator overhead.

All funding configurations matched in private allocation counts and
bytes across all variants. At 100,000 offers start allocated 813,822
bytes in 33 calls for serial and 4,813,790 in 35 calls for wide. Restore
added 216 bytes and four calls over start in both shapes. Capture took
184 bytes in two calls. The prefix, suffix and retry had zero allocator
traffic. Teardown balanced total allocated and freed bytes.

## Ordinary settlement

The [storage control](throughput.md#ordinary-settlement) has no advances.
Ranges of process medians in ms for one million claims, one run per plan.

| Case | M2.5c drain | M2.5d drain | M2.5c retry | M2.5d retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 25.46–27.64 | 26.34–26.92 | 44.64–47.65 | 42.70–44.87 |
| Refused | 18.56–18.97 | 19.17–20.02 | 30.24–30.45 | 32.13–34.74 |
| Serial | 51.50–52.60 | 52.80–56.15 | 90.63–109.48 | 93.19–104.81 |
| Permuted | 75.69–77.27 | 75.38–75.71 | 139.49–149.25 | 144.34–148.15 |
| Wide | 11.15–11.72 | 11.40–12.26 | 13.40–16.98 | 15.62–16.90 |

All 57 configurations matched in live bytes and worker setup allocation
statistics. Process peaks were 730.28–730.95 MB and 730.40 MB.

## P09 decision

The first implementation built complete deliveries for due-time checks.
Two wide suffix medians were 2.74 and 3.13 ms. Using the checked instant
directly in ordering, accounting and scheduling, and inlining the small
accessors, brought the median to 1.77 ms. Keep that path. The wide retry
median still rose by 0.27 ms per 100,000 requests, about 2.7 ns each.
That suffix retries the approval batch after all guards have run. It
rereads wider rules. The ranges overlap and the probe cannot attribute
all variation to layout. Ordinary Refused retry and Serial drain also
rose by 3.09 and 2.43 ms per million claims respectively. Those paths
do no policy work. Retain both controls for later scheduler changes.

Accept the 8F shared byte increase for direct typed reads, bounded
per-offer work and unchanged private memory. A separate guard dictionary
would add a lookup and require a second table when every rule differs.
The larger authoring map matters for construction peaks. Serial notice
validation, lowering and context construction together cost about
2.53 ms extra per 100,000 offers by summed medians. Reuse plans across
runs. These observed costs do not bound other workloads or establish
a general speedup.
