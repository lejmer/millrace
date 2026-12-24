# M3.2b requirement checks

## Method

The [probe](../../crates/millrace/benches/requirements.rs) repeats the
13 fixture rows to 1,025 independent decisions, with 64 lanes and three
outputs. Use the same values and mechanism with and without the mandate.
The sparse selection reverses 17 rows at stride 61. The dense selection
ends in a single-lane block. Set B to 200% in that last row to reject
the whole attempt, then restore it. These original timings exclude
draws and exports. The [exit controls](m3-review.md) add a first-row
failure and measure export separately.

```sh
cargo bench --locked -p millrace --bench requirements --bench compile --bench constraints --bench allocations --no-run
cargo test --locked --release --workspace
```

Run each optimized binary separately on Windows x86-64, Intel Core Ultra
9 275HX, Rust 1.100.1 MSVC, one worker, affinity mask 4. Compare with
`ae06453` using the same probe with only its unconstrained arm on that
revision. Ranges span two processes. After a separate first call, time
1,000 individual calls including teardown of each temporary. Record
wall time as a CPU proxy. stats_alloc 0.1.10 counts heap traffic.
Requested bytes include net growth. Retained bytes exclude the model,
allocator metadata and transient resize overlap. Poll peak process
working set every 10 ms. The full probe reached 5.08–5.64 MB.

## Costs

| Operation | Median µs | p99 µs | Calls + growths | Requested B | Retained B |
| --- | ---: | ---: | ---: | ---: | ---: |
| Compile plain | 2.1–2.5 | 2.4–2.6 | 11 + 2 | 5,328 | 2,280 |
| Compile deferred | 3.8 | 4.8–5.5 | 18 + 4 | 9,088 | 3,392 |
| Compile fixed weights at limit | 5.4 | 5.9–6.0 | 30 + 6 | 13,032 | 3,312 |
| Reject fixed weights | 2.7 | 2.8–4.1 | 14 + 4 | 5,696 | 0 |
| Prepare plain | 4.4–4.8 | 7.1–7.3 | 30 + 11 | 8,456 | 1,912 |
| Prepare deferred | 5.0–5.2 | 6.2–8.0 | 30 + 13 | 10,340 | 2,292 |
| Sparse plain | 4.6–4.7 | 5.5–6.3 | 0 | 0 | 0 |
| Sparse deferred | 5.5 | 5.7–6.4 | 0 | 0 | 0 |
| Dense plain | 258.1–258.2 | 328.1–332.6 | 0 | 0 | 0 |
| Dense deferred | 304.4–306.3 | 401.8–411.7 | 0 | 0 | 0 |
| Late abort | 302.3–302.6 | 383.7–402.4 | 0 | 0 | 0 |
| Corrected series | 304.2–304.5 | 371.7–389.3 | 0 | 0 | 0 |

First checked compilation took 49.9–52.0 µs and preparation 29.6–35.2 µs.
Starting a run with prebuilt columns requested 163,113 B plain and
163,161 B checked. Scratch rose from 12,848 to 12,896 B. First corrected
activation took 311.8–363.7 µs. Activation, rejection and retry had zero
heap traffic, including first calls. The probe checks the sequence before
and after retry. The [conformance tests](../../crates/millrace/tests/reference/requirements.rs)
also compare exact results and error evidence. Scheduled rejection
preserved the checkpoint. Two-process settlement replay passed.

Plain dense time was 258.8–258.9 µs at baseline. Plain plan heap and
worker scratch stayed fixed. The plan handle grew from 56 to 72 B.
The compile control (seven batches of 50,000) measured 1.444–1.777 µs
before and 1.412–1.460 µs after. The [candidate control](constraints.md)
at 4,096 uses took 324–404 µs before and 304–310 µs after. Variation
precludes a speedup claim. The allocation control still has zero warm
and retry traffic through width 1,024.

## Decision and bounds

Accept the measured 18–19% median dense overhead for enforcing three
exact comparisons and the weight sum on mutable rows. Nine scoped uses
share three checks. There is no per-row evidence allocation. The work
scales with selected rows times demanded operations and checks, plus
mask traversal. A late failure can cost a full activation. The limit
on emitted instructions also applies to guarded checks.

For D reachable definitions and inputs and K uses, the solver needs
O(D + K) extra space and one topological pass plus indexed operand
lookups. A static decision triggers a second graph traversal and type
check while pruning dependencies. This explains the higher fixed-valid
compile cost. Accept it once per plan to remove the sum at execution.
Large independent predicate trees, many distinct guards, parallel
execution and export are outside these measurements.
