# M2.2.1 comparative verification

The storage review compares the [original engine and probe](https://github.com/lejmer/millrace/commit/43b2e9ecd1e5916fed108f76136ce53931870e56)
with [M2.2.1e](https://github.com/lejmer/millrace/commit/ba13ef896caf1aa439cae4cf5cc80ebaa6ddfaf4).
M2.2.1f and M2.2.1g add tests, measurements and the
[restore contract](../design/restore.md). Production code is unchanged.

## Reproduce the comparison

Windows x86-64 MSVC, Intel Core Ultra 9 275HX, Rust 1.100.1, release,
one worker, system allocator and the locked stats_alloc 0.1.10 supplied
from local source. No random drivers. Run each probe in its own process.

```sh
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench branches
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench schedule
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench allocations
cargo test --locked --release -p millrace --test reference --test bytecode -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
```

The [original probe](storage.md#workloads) counted outcomes and inbox
lengths in the timed loop. The current [storage probe](../../crates/millrace/benches/storage.rs)
reads each record. For a matched comparison use two working copies.

1. In the baseline replace just `sweep` and `measure` with this revision's
   functions. Change their `&OpeningBalances<'_>` parameter type to
   `&SettlementPlan`. Destructure the old slices by value in all three
   timed loops (`for &notice` and `for &outcome`). Check the request
   occurrence against `OccurrenceId(processed)` in the old audit too.
2. On this revision keep the original ten cases in the same order in
   `main`. Restrict eight-run measurements to Plain, Serial and Backlog.
   Keep the full audit, warm-up, sample count and three sizes in both.
3. Run the storage command in each copy. Run the unfiltered suite on
   the current revision separately. The other commands use unmodified
   probes. The reference comparison uses the same fund fixture on both
   revisions.

## Matched settlement runs

All 33 configurations passed on both revisions. The audit abandons the
first attempt at each instant and checks sequences, pending counts,
request identities and dispositions, notice identity, payload, occurrence,
availability and order, balances and outstanding amounts. Timed drains
read every outcome and notice. Retry also reads each due notice in an
abandoned attempt before each commit. All fixed-capacity drains, including
retry, had zero allocator traffic and run teardown balanced allocated bytes.

Each cell goes from baseline to current. One million claims per single run.
Rows marked ×8 share one plan for 100,000 claims, advancing eight live runs
round-robin on one thread. Shared MB includes the checked opening binding
where separate. Private MB sums retained run heaps. MB means 1,000,000
bytes. Exclude allocator headers and stack handles. Setup, drain and drop
are separate medians in ms after one warm-up and seven new runs. Retry is
an alternative drain measured the same way. Empty queues have no drain.

| Case | Shared MB | Private MB | Setup ms | Drain ms | Retry ms | Drop ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Dormant | 96.000 → 40.000 | 24.000 → 4.000 | 6.04 → 0.77 | – | – | 0.60 → 0.11 |
| Unissued | 96.000 → 88.000 | 312.000 → 4.127 | 6.04 → 0.75 | – | – | 0.61 → 0.11 |
| Plain | 240.000 → 152.000 | 24.000 → 4.000 | 5.99 → 0.79 | 34.13 → 22.33 | 61.38 → 36.82 | 0.65 → 0.12 |
| Sparse | 240.000 → 152.480 | 26.880 → 4.001 | 6.12 → 0.77 | 34.69 → 24.37 | 60.60 → 39.63 | 0.69 → 0.13 |
| Serial | 240.000 → 200.000 | 312.000 → 4.127 | 6.04 → 0.90 | 91.74 → 51.31 | 158.59 → 91.09 | 0.77 → 0.14 |
| Backlog | 240.000 → 200.000 | 312.000 → 4.127 | 6.19 → 0.80 | 301.31 → 53.10 | 435.26 → 94.96 | 3.49 → 0.16 |
| Burst | 240.000 → 200.000 | 312.000 → 4.127 | 6.09 → 0.85 | 418.86 → 39.88 | 652.48 → 83.45 | 6.92 → 0.14 |
| Refused | 240.000 → 200.000 | 312.000 → 4.127 | 6.08 → 0.80 | 31.02 → 19.92 | 54.21 → 28.62 | 0.67 → 0.12 |
| Wide | 240.000 → 152.000 | 128.000 → 6.000 | 6.16 → 0.89 | 35.25 → 15.77 | 54.90 → 23.02 | 2.94 → 0.16 |
| Scatter | 272.000 → 176.000 | 136.000 → 38.000 | 9.32 → 3.18 | 54.51 → 29.52 | 93.34 → 41.98 | 3.33 → 1.49 |
| Plain ×8 | 24.000 → 15.200 | 19.201 → 3.200 | 4.88 → 0.56 | 30.71 → 21.50 | 57.19 → 35.01 | 0.60 → 0.24 |
| Serial ×8 | 24.000 → 20.000 | 249.601 → 3.302 | 4.93 → 0.80 | 73.13 → 39.03 | 143.39 → 76.23 | 0.74 → 0.24 |
| Backlog ×8 | 24.000 → 20.000 | 249.601 → 3.302 | 5.02 → 0.80 | 309.23 → 39.16 | 415.24 → 79.97 | 3.26 → 0.23 |

At one million claims, Backlog drain ranges were 298.91–318.77 ms and
51.83–55.77 ms. Burst ranged over 411.41–427.97 and 39.18–43.41 ms.
Serial ranged over 89.35–99.91 and 48.82–52.90 ms. Compare within each
row. Burst delivers many notices in one commit while Backlog delivers
one per commit. At 1,000, 100,000 and 1,000,000 claims, Backlog medians
in ns per claim were 168.2, 226.5 and 301.3 before and 50.3, 53.6 and
53.1 after. Serial was 89.4, 93.7 and 91.7 before and 46.1, 47.2 and
51.3 after.

The matched processes used 41.72 and 15.81 CPU seconds. Windows peak
working sets observed by polling every 10 ms were 857,427,968 and
729,935,872 bytes including authoring, validation, lowering and teardown.
The private heap reduction is much greater than the process peak
reduction. Reserved memory need not be resident and compilation still
has large overlapping allocations.

### Costs that remain

- **Compilation and binding.** Serial validation and lowering took
  302.69 and 223.56 ms before, 201.18 and 127.07 ms after. Gross compiler
  requests fell from 439,237,224 bytes in 333,337 calls to 336,000,064
  in ten. Scatter validation rose from 305.90 to 322.62 ms. Lowering
  fell from 450.15 to 261.95 ms. Binding the 1,000,001 opening balances
  separately added 11.62 ms and 8,000,008 bytes once. These are single
  observations. The same validated binding can serve multiple runs.
- **Private capacity.** Serial run setup fell from nine allocations to
  six. Wide and Scatter rose from six to seven because the grouped
  write set uses a direct position index. Initialising this table costs
  O(accounts) once when the account count fits the payment bound.
  The [sorting comparison](posting-scratch.md) covers the alternative.
  The run handle grew from 376 to 432 bytes. The [conditional index](conditional-scheduling.md)
  still scales with declared routes, including unissued ones. Unissued
  retained 127,000 bytes more than Dormant per million declarations.
- **Uneven work.** The full 57 configurations passed separately.
  At one million claims the shuffled burst (Permuted) took 103.11 ms
  versus 41.26 ms in plan order. Scattered claim reads remain expensive.
  Two issued notices across the inactive range (Gaps) drained in 0.4 µs.
  A million incoming payments overflowing the final balance failed in
  7.12 ms (6.94–7.18) over seven timed attempts without publication or
  allocations. The full process peaked at 730,103,808 bytes.
- **Sparse access.** With 1,024 claims and two touched accounts, observed
  medians were 21.88, 19.04, 20.61 and 23.54 ns per payment at 1,000,
  10,000, 100,000 and 1,000,000 accounts. The last case ranged from
  20.12 to 65.43 ns. A second process gave 23.44 ns (22.95–23.73).
  Strided stable-ID lookups there cost 108.69 ns each. Keep resolved
  slots inside the hot path. The calendar probe at 100,000 deliveries
  and width 32 took 55.28 ns per batch for a full drain.

## Numerical execution and observation

The [deadline workload](numerical-storage.md) repeated 100,000 checks
including both inputs, VM, evidence and joint publication at 98.53 ns
per check (96.75–104.66 across seven sweeps). The extra failure,
discard and commit pass took 23.48 ms. Both recorded zero allocator
traffic after binding. The capacity probe retained 226,052,592 bytes
for one million fund rows and result positions, saving 8,000,000 bytes
against the original two ID buffers. Owned explanations still allocate.
Borrowing and warmed export remain allocation-free.

The fund probe checks dense and sparse results after each sample.
At width 256 a first full reference comparison gave 266.54 → 295.99 ms
for a million dense rows. To investigate, repeat only
`scale::measure_population` in four pairs, alternating which revision
runs first. Each process warms up then measures five samples per case.

| Width | Baseline dense range, ms | Current dense range, ms | Baseline sparse range, µs | Current sparse range, µs |
| ---: | ---: | ---: | ---: | ---: |
| 64 | 265.94–274.41 | 263.43–271.06 | 4.56–4.89 | 4.66–4.77 |
| 256 | 260.56–264.34 | 259.88–266.28 | 4.58–4.84 | 4.68–5.12 |
| 1,024 | 261.67–266.18 | 259.44–278.40 | 4.63–4.72 | 4.61–5.28 |

The ranges cover process medians. Sparse samples average 256 calls on
17 rows. The initial dense slowdown did not repeat consistently. Sparse
validation still makes a bounded extra pass over the selected indices.
Keep the storage saving and first-error guarantee. No general numerical
speed improvement follows from these timings.

On 65,536 rows the late VM failure medians were 260.75 and 261.50 µs.
For position 6, after warm-up and 1,000 observations, explanation median
and p99 went from 1.6/1.7 to 1.6/1.8 µs, JSON export from 2.9/3.2 to
3.0/3.2 µs. Borrowed view p99 stayed at 100 ns. The allocation and
deadline processes peaked at 312,291,328 and 43,945,984 bytes.

## Copying or sharing balances

The [branch probe](../../crates/millrace/benches/branches.rs) isolates
one column of 1,048,576 i64 balances. Keep the parent and eight children
alive. Each child leaves its balances unchanged, transfers a distinct
amount between the endpoints, or transfers that amount within every
adjacent pair. Repeat the write on the same rows. Verify every parent
and child balance outside timing and require zero second-pass allocator
traffic and balanced release. This measures a storage choice in isolation.
The runtime has no fork API.

One warm-up and seven samples per case. Each child owns its own vector
or page table. Bytes below include Arc headers and table capacity.
The last three columns count all additional child bytes above the live
parent, including the tables and any pages copied on first write.

| Layout | Parent bytes | Read-only | Two rows per child | All rows |
| --- | ---: | ---: | ---: | ---: |
| Contiguous | 8,388,608 | 67,108,864 | 67,108,864 | 67,108,864 |
| 4 KiB pages | 8,437,760 | 131,072 | 196,864 | 67,502,080 |
| 64 KiB pages | 8,391,680 | 8,192 | 1,057,024 | 67,133,440 |

Median µs across all eight children. Open builds the parent. Drop
releases all children and the parent. Sparse writes to the contiguous
column approach timer resolution.

| Layout and edits | Open | Fork | First write | Repeat | Drop |
| --- | ---: | ---: | ---: | ---: | ---: |
| Contiguous, endpoints | 2,382 | 16,652 | 0.2 | 0.1 | 2,325 |
| 4 KiB, endpoints | 2,490 | 101 | 6.4 | 0.1 | 635 |
| 64 KiB, endpoints | 3,383 | 6 | 394 | 0.2 | 630 |
| Contiguous, dense | 2,319 | 16,260 | 2,990 | 3,005 | 2,271 |
| 4 KiB, dense | 2,605 | 100 | 22,369 | 5,256 | 6,107 |
| 64 KiB, dense | 3,532 | 8 | 28,125 | 4,825 | 4,312 |

The parent cost one, 2,049 or 129 allocations respectively. Forking
used eight allocations in each case. The two paged layouts allocated
16 pages for endpoint edits and 16,384 or 1,024 for dense edits.
First dense writes ranged over 2.90–3.60, 21.08–23.62 and
27.29–28.46 ms respectively. A second process gave medians of 3.24,
22.76 and 27.98 ms. Peak working set was 86,630,400 bytes in both
processes. CPU time was 1.81 and 1.84 seconds.

With B children, P pages and K distinct child-page writes, flat page
tables cost O(BP) entries and reference updates, plus K page copies.
The pinned parent keeps original pages live. Dense mutation can copy
the whole column and still pay for the tables. Keep contiguous private
state for the first writable restore. Revisit 4 KiB chunks for many
sparsely edited siblings once full-run measurements include claim rows,
evidence, history retention and safe allocation before publication.

These comparisons verify exact committed behaviour, retry and isolation
within their fixtures. They leave durable checkpoint size, restore latency,
individual event tails, phase-specific resident peaks, deep branch chains
and multi-worker execution for the corresponding implementations.
