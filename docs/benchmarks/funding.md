# M2.4 scheduled funding measurements

This is the first baseline for [scheduled advances](../design/execution.md#scheduled-advances-in-m24).
The control for existing work was [M2.3](https://github.com/lejmer/millrace/commit/95365c90c63985a8050a725eb394a09156a32011).
The [implementation plan](../contributing/implementation.md#m24-verification) identifies the measured revision.

```sh
cargo bench --locked -p millrace --bench funding
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench storage -- checkpoints
```

All probes ran in optimised builds under Windows x86-64 MSVC, Rust
1.100.1, Intel Core Ultra 9 275HX, one worker, affinity mask 4. We used
the system allocator and a local source override of the locked stats_alloc
0.1.10. PeakWorkingSet64 was polled every 10 ms in separate benchmark
processes including fixture construction. Timings are wall time with
instrumentation. All calendars are deterministic. No random drivers
or disk I/O enter the timed phases.

## Work and checks

The [funding probe](../../crates/millrace/benches/funding.rs) extends
the two-minute example. Each offer is SEK 40 and has a dedicated lender
account. Even indices start with SEK 100, odd indices with SEK 39.99.
The same policy can exercise each offer once. The clock reports issuance
at 15:58. The first delivery is at (16:00, 0). In serial runs delivery i
uses batch 2i. In wide runs all offers arrive in batch 0. Approvals
follow in the next batch. The timing patterns have different numbers of
commits. They test scaling and cannot establish a speedup over each other.

The parent commits the trigger and first offer batch and captures a
checkpoint before any approval. A second run reconstructs that prefix
and then abandons one attempt before every remaining commit. Both paths
include a VM deadline check at (16:00, 1), C7 settlement at 16:01 and
notice at 16:02. Each consumes every loan decision, counts approvals,
payments and notices, checks final cash and the SEK 40 shortfall and
verifies byte-identical final checkpoints and no divergent commit.
Comparison is outside the timings. All setup and teardown allocations
balance. Prefix, suffix and retry report zero allocator traffic.

## Preparation and live storage

Single observations in µs after model construction. Validation and
lowering cover settlement. Binding checks openings. The stamp phase
binds the replay context after preparing the width-one VM. The shared
plan column excludes model data, opening balances and numerical code.
Private bytes include a 128-byte append budget, VM state and scratch.
They count heap allocations less 368 bytes released during startup.

| Offers | Pattern | Validate | Lower | Bind | Stamp | Plan bytes | Private bytes | Setup calls |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Serial | 37.8 | 40.8 | 0.5 | 17.1 | 628 | 1,022 | 35 |
| 1,000 | Serial | 242.1 | 150.9 | 2.4 | 46.1 | 180,448 | 9,126 | 33 |
| 1,000 | Wide | 232.3 | 138.9 | 3.2 | 47.1 | 180,448 | 49,094 | 35 |
| 100,000 | Serial | 30,982.4 | 18,126.0 | 869.9 | 4,605.5 | 18,000,448 | 813,502 | 33 |
| 100,000 | Wide | 33,316.2 | 18,531.7 | 820.8 | 4,814.6 | 18,000,448 | 4,813,470 | 35 |

The first validator used ordered maps and sets for offer lookup and
collision checks. At 100,000 offers it requested 26,875,696 bytes in
83,335 allocations. The final sorted arrays requested 21,600,352 bytes
in 10 allocations. Lowering requested 18,800,472 bytes in 10 allocations.
Temporary validation indexes scale with the number of rules. Validation
scans the calendar and declarations once for cross-source collisions,
uses ordered lookups for IDs and competing debits and sorts per-rule
keys. Empty rule sets skip these passes.

The [layout](../design/storage.md#scheduled-advances-in-m24) shares
identities, times, amounts and account slots. In the serial probe only
one request can be pending. Per-run memory is dominated by opening
cash copied into writable balances and a funded bit per rule.
The wide case also reserves request and approval slots and a grouped
posting index. Work scales with due offers and requests. Unrelated
batches inspect at most the next rule. The funding process peaked at
73,068,544 bytes and used 0.77 CPU seconds.

## Execution

Medians in µs after one warm-up and seven samples. Restore includes a
private run, prefix execution, index reconstruction and worker replacement
from an in-memory checkpoint. Drop covers both runs and the checkpoint.

| Offers | Pattern | Init | Prefix | Capture | Restore | Suffix | Retry suffix | Drop |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Serial | 3.3 | 0.3 | 0.5 | 4.5 | 1.1 | 1.1 | 3.5 |
| 1,000 | Serial | 1.4 | 0.1 | 2.6 | 4.4 | 109.8 | 149.5 | 1.4 |
| 1,000 | Wide | 3.6 | 2.5 | 20.6 | 28.4 | 25.3 | 30.5 | 7.8 |
| 100,000 | Serial | 138.8 | 1.7 | 248.9 | 382.9 | 10,991.6 | 15,577.0 | 119.5 |
| 100,000 | Wide | 210.2 | 621.2 | 2,028.8 | 2,809.0 | 2,530.0 | 3,374.3 | 408.4 |

At 100,000 offers, observed serial suffix times were 10.53–12.34 ms
and wide times 2.43–2.83 ms. With retry the ranges were 15.14–15.97
and 3.12–3.78 ms. Restore took 0.37–0.44 ms with one pending request
and 2.74–3.17 ms with 100,000 pending. Each cut used 144 bytes and
capture allocated 184 bytes in two calls. There had been no numerical
activation at the cut. The pinned inputs and consumed positions determine
the requests. Changing any relevant rule invalidates resume.

The [checkpoint control](checkpoints.md) also passed. With one million
pending C7-style notices, this revision took 6.59 ms to capture,
37.09 ms to restore (35.97–39.56 ms) and 22.59 ms to continue. Restore
requested 4,127,050 bytes in six allocations. The process peaked at
693,690,368 bytes including plan construction.

## Ordinary settlement controls

We rebuilt the unchanged [sparse payment](../../crates/millrace/benches/settlement.rs)
and [storage](../../crates/millrace/benches/storage.rs) probes against
both revisions. Each value is the median of seven samples after warm-up.
We ran two control processes and repeated the final storage executable
three times. CPU scheduling outside the process and memory traffic were
uncontrolled. All 57 ordinary storage cases matched the control's setup
allocation calls and bytes. The settlement handle grew from 432 to 440
bytes for the optional pointer. The largest observed storage working set
was 730,714,112 bytes for the control and 730,394,624 for M2.4.

With 1,024 sequential transfers across a million accounts, control
medians were 23.24 and 23.73 ns/payment. M2.4 measured 21.19 and
20.51 ns, or 36.52 and 36.33 ns with an abort before each success.
The latter process measured 20.51–20.70 ns without retry and
35.74–37.89 ns with retry. Each run requested 8,004,130 bytes in five
allocations at setup, with no later traffic in the timed loop. At
1,000 accounts M2.4 medians were 20.31 and 21.78 ns.

Below are process medians in ms for one million claims, one active run
and full outcome and notice reads. Retry abandons each first attempt
after reading its due notices. See the [workload definitions](storage.md#workloads)
and [notice variants](conditional-scheduling.md).

| Case | M2.3 | M2.4 | M2.3 retry | M2.4 retry |
| --- | --- | --- | --- | --- |
| Plain | 26.40, 26.23 | 25.17, 25.26, 25.29 | 44.57, 44.02 | 43.19, 43.20, 42.55 |
| Sparse | 27.90, 27.39 | 26.69, 26.84, 26.75 | 46.03, 46.24 | 44.92, 44.79, 44.64 |
| Serial | 50.16, 51.52 | 49.16, 48.82, 48.88 | 87.96, 90.54 | 96.46, 93.70, 92.36 |
| Shuffled | 50.74, 50.56 | 48.85, 48.79, 48.59 | 87.56, 88.00 | 96.97, 93.11, 92.61 |
| Backlog | 56.00, 54.41 | 54.14, 52.08, 51.99 | 95.90, 95.86 | 101.67, 99.83, 100.12 |
| Burst | 42.40, 41.82 | 41.74, 41.40, 41.73 | 73.39, 74.17 | 74.75, 74.03, 73.92 |
| Permuted | 137.86, 137.76 | 153.87, 156.27, 147.90 | 196.77, 197.00 | 211.62, 208.90, 218.84 |
| Refused | 16.87, 16.80 | 18.79, 18.46, 18.61 | 28.03, 27.97 | 31.15, 30.97, 30.95 |
| Wide | 15.24, 19.17 | 16.53, 16.34, 19.15 | 24.06, 32.62 | 24.02, 23.86, 24.48 |
| Scatter | 30.45, 30.89 | 35.18, 32.49, 31.27 | 51.00, 49.56 | 50.96, 50.19, 50.47 |
| Mixed | 25.17, 25.27 | 28.95, 33.11, 25.20 | 40.02, 39.44 | 43.83, 47.89, 40.44 |
| Thin | 15.00, 15.99 | 15.88, 18.26, 15.23 | 24.22, 25.57 | 25.20, 29.40, 22.37 |
| Rejected | 12.14, 13.94 | 12.12, 13.24, 12.29 | 21.82, 22.51 | 19.88, 20.68, 19.33 |
| Gather | 22.69, 22.65 | 22.06, 22.19, 19.27 | 37.23, 38.36 | 35.99, 37.67, 36.04 |

## Decision

The initial implementation checked for loan state on each ledger reset
and publication. It took about 25–26 ns for the sparse payment control.
We moved principal storage into the optional runtime component, shared
the external membership test with time selection, skipped request
processing for notice-only batches and avoided sorting a single transfer.
These changes recovered ordinary payment throughput. They also kept the
M2.3 backlog within its earlier range or faster on this machine.

Some costs remain. Refused took about 1.6–2.0 ms more per million
refusals and Permuted took 10–19 ms more per million requests and
their simultaneous shuffled notices. Serial and Backlog retry also
took longer. Mixed ranged from 25.20 to 33.11 ms and Thin from 15.23
to 18.26 ms. Retaining separate payment and notice publication guards
in a trial still took 19.19 ms for Refused and 149.83 ms for Permuted
and raised Plain to 28.03 ms. We discarded that trial.

The shared scheduler checks an optional source and selects an additional
inbox variant. These ordinary cases have no loan lists to traverse.
The measurements do not isolate instruction layout, branch or memory
effects. Retain the single atomic scheduler for the prototype. The extra
work is bounded by a constant per batch and per inbox read on plans
without offers. The observed timings are not worst-case guarantees.
Carry Refused, Permuted and abort-heavy runs into the next review before
adding more event sources. No parallel or general throughput claim follows.
