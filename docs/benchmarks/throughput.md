# M2.5b settlement throughput

[Review finding 5](../reviews/m2.md#ordinary-throughput-remains-an-open-correctness-issue)
covers ordinary throughput and paired execution. This comparison addresses
the settlement path. Prefix replay is tracked separately in M2.5f.

## Method

Controls are [M2.3](https://github.com/lejmer/millrace/commit/95365c90c63985a8050a725eb394a09156a32011)
and [M2.5a](https://github.com/lejmer/millrace/commit/262977209cec0a1f8effbe73be87cb8297e48629).
Use the revision introducing this note for M2.5b. Use the existing
[storage](storage.md#workloads), [sparse](../../crates/millrace/benches/settlement.rs)
and [funding](funding.md#work-and-checks) probes unchanged. For M2.5a
also copy the [phase probe](../../crates/millrace/benches/settlement_phases.rs)
and its Cargo bench target. M2.3 predates advances.

```sh
cargo bench --locked -p millrace --bench settlement_phases
cargo bench --locked -p millrace --bench funding
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench schedule
cargo bench --locked -p millrace --bench storage
```

Windows x86-64 MSVC, Rust 1.100.1, Intel Core Ultra 9 275HX. One
worker, process affinity mask 4, system allocator instrumented by
stats_alloc 0.1.10 via local source override. Built with `--no-run`,
then launched each release binary separately. We used the last two full
control rounds and two runs of the final build. Each round ran M2.3,
M2.5a and M2.5b in order, with development trials before the first
M2.5b run.
The standalone queue used the two closest schedule runs per control.
Each execution range spans two process medians, with seven timed
samples per process after warm-up. Wall times include instrumentation.
Background activity and cache state were uncontrolled. Range endpoints
describe these runs only. All inputs are deterministic.

## Isolating work at the deadline

The same external calendar includes the offer, another use one second
later and the check at (16:00, 1). Omit the advance rule, attach it to
the later use, or attach it to the original use so the draw is due now.
Within each column pair, only the implementation changes.

Each sample repeats one operation 200,000 times at this fixed cut.
Selection reads the next instant. Reset clears reusable scratch on a
fresh ledger with the same plan. Abort stages the whole next batch and
drops it. Read timings traverse one staged inbox, consuming every
record. The deadline port contains one record. The draw port contains
one only in the due case. These isolated timings include optimizer
barriers and cannot be summed to predict a drain. All timed loops
assert zero allocator traffic. After abandonment the probe checks the
cursor and cash, commits once and verifies the draw and principal.

Nanoseconds per operation, with each pair showing M2.5a then M2.5b.

| Operation | None A | None B | Dormant A | Dormant B | Due A | Due B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Select next instant | 0.94–1.01 | 1.78–1.82 | 1.52–1.53 | 0.87–0.91 | 2.18–2.18 | 1.92–1.98 |
| Reset scratch | 0.65–0.70 | 0.65–0.66 | 0.65–0.65 | 0.65–0.68 | 0.65–0.65 | 0.65–0.65 |
| Stage and abandon | 7.16–7.23 | 7.39–7.80 | 10.04–10.75 | 8.96–9.20 | 20.47–20.84 | 19.15–19.16 |
| Read deadline | 5.35–5.38 | 5.30–5.80 | 10.91–10.94 | 5.24–5.25 | 12.86–12.87 | 5.24–5.25 |
| Read empty notice port | 1.31–1.31 | 1.33–1.36 | 6.12–6.12 | 1.43–1.45 | 7.59–8.16 | 5.02–5.24 |
| Read draw port | 1.31–1.33 | 1.38–1.42 | 6.11–6.12 | 1.38–1.41 | 20.43–20.58 | 15.06–15.52 |

Reset is cheap in all three cases. With a facility, checking external
ports first avoids a draw lookup on every deadline read. Port
disjointness makes this safe. Empty draw lists need no search or buffer
rotation. An idle commit still expires the previous draw. Selection and
abandonment actually got slower in the plan with no facility. These
small differences do not by themselves explain whole-run timing.

## Ordinary settlement

Milliseconds for one run with a million claims. The [storage probe](../../crates/millrace/benches/storage.rs)
consumes all outcomes and notices. Retry also reads the staged notices
and abandons the first attempt at every instant. All revisions process
the same uses in the same order within each row.

| Case | M2.3 | M2.5a | M2.5b | M2.3 retry | M2.5a retry | M2.5b retry |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Plain | 26.25–26.30 | 26.40–26.76 | 25.34–25.64 | 43.83–44.45 | 43.53–43.84 | 42.70–42.95 |
| Sparse | 27.90–28.34 | 27.48–27.88 | 26.93–27.11 | 45.13–46.17 | 45.12–45.33 | 43.88–44.19 |
| Serial | 50.11–50.94 | 50.53–50.66 | 50.91–51.64 | 87.55–87.97 | 91.53–93.09 | 91.43–93.89 |
| Shuffled | 49.93–50.59 | 50.42–50.80 | 50.52–51.09 | 87.07–87.77 | 91.69–96.10 | 92.28–93.40 |
| Backlog | 55.29–56.17 | 52.39–52.83 | 53.85–56.13 | 95.86–96.66 | 101.92–102.58 | 95.55–99.54 |
| Burst | 41.98–43.94 | 41.77–41.91 | 37.62–37.67 | 73.10–76.86 | 74.53–75.25 | 63.89–64.75 |
| Permuted | 138.48–141.28 | 139.75–145.09 | 74.91–75.62 | 200.92–202.36 | 216.07–233.93 | 137.74–140.02 |
| Refused | 16.84–16.85 | 19.46–19.58 | 18.81–18.97 | 27.89–27.98 | 32.11–32.46 | 30.47–30.58 |
| Wide | 16.91–19.02 | 16.56–16.67 | 11.45–11.59 | 28.99–32.38 | 27.20–27.45 | 14.58–16.96 |
| Scatter | 30.37–30.69 | 28.76–28.96 | 23.89–24.01 | 49.68–49.72 | 45.53–46.22 | 34.53–36.60 |
| Mixed | 24.83–29.14 | 23.53–23.98 | 18.42–19.36 | 39.58–41.34 | 37.18–37.58 | 25.89–27.91 |
| Thin | 15.97–16.08 | 14.50–14.62 | 9.26–9.59 | 25.11–25.60 | 22.48–22.64 | 12.55–12.75 |
| Rejected | 13.47–13.53 | 12.25–12.29 | 7.28–7.39 | 21.95–21.97 | 19.25–19.54 | 9.62–9.95 |
| Gather | 22.67–22.67 | 20.23–20.34 | 14.87–14.92 | 37.63–38.05 | 32.55–32.66 | 22.08–22.13 |

Refused yields one rejection per batch, so its values also give ns per
batch and per request. Serial and Backlog each have two million batches,
one record each. Serial therefore takes 25.46–25.82 ns per committed
batch in M2.5b and 45.72–46.95 with retry. Permuted has a million
requests and one final batch delivering a million notices in a different
order. M2.5b costs 74.91–75.62 ns per batch on average and 37.46–37.81
ns per committed record. The final batch still has to deliver all its
records. The Gaps control issues only two notices among a million routes.
At 0.4–0.5 µs for a full drain across revisions, timer resolution limits
what we can infer.

The gain depends on size. At 1,000 claims Permuted took 40.40–46.20 ns
per claim against 38.70–39.60 in M2.5a. At 100,000 it took 41.31–42.12
against 59.76–59.90. Refused took 21.20–25.40 against 19.00–19.50 at
1,000 and 18.48–18.52 against 19.62–19.78 at 100,000.

The separate 1,024-payment probe over a million accounts took
23.14–23.44, 20.70–20.80 and 21.88–22.07 ns per payment in revision
order. With abandonment the ranges were 41.02–41.41, 36.52–37.50 and
37.89–38.28. This gives back some of the gain since M2.3.

## Standalone calendar

The [queue probe](../../crates/millrace/benches/schedule.rs) measures
100,000 external uses without ledger work. Times are ns per batch.
First includes constructing a queue and stopping after one batch.

| Width and extent | M2.3 | M2.5a | M2.5b |
| --- | ---: | ---: | ---: |
| 1 full | 3.51–3.54 | 3.52–3.55 | 4.38–4.74 |
| 1 first | 5.59–5.61 | 5.61–5.65 | 6.50–7.99 |
| 32 full | 63.19–63.22 | 62.91–64.19 | 56.17–61.26 |
| 32 first | 33.21–33.47 | 32.67–33.70 | 35.48–41.37 |

A width-one calendar tests the serial flag. For wider
calendars the same ordered prefix search now serves both external
deliveries and settlement requests. Doubling a probe distance then
bisecting costs O(log(1 + width)) comparisons even when the remaining
horizon is long. A known singleton takes constant work. This removes
a separate linear scan before visiting wide batches. All ranked uses
at the same instant remain in the batch.

## Funding and replay

Microseconds at 100,000 offers. Init builds the worker. Restore
reconstructs the prefix before first approval. Suffix completes the run.
Retry completes the restored run with one abandonment per instant.

| Phase | M2.5a | M2.5b |
| --- | ---: | ---: |
| Serial init | 134.00–137.40 | 134.90–135.40 |
| Serial restore | 364.90–372.30 | 363.60–377.20 |
| Serial suffix | 9,767.50–10,183.10 | 8,483.10–8,752.30 |
| Serial retry | 14,538.90–15,119.90 | 12,645.90–12,992.40 |
| Wide init | 230.00–230.10 | 223.60–228.30 |
| Wide restore | 2,687.70–2,697.30 | 2,521.70–2,577.30 |
| Wide suffix | 1,602.80–1,615.40 | 1,584.20–1,611.70 |
| Wide retry | 2,285.20–2,346.00 | 2,233.30–2,342.70 |

For each revision the parent and replay agreed on all commits and
produced byte-identical final checkpoints. The storage audits also
checked refusal, balances, notice order, identity and pressure after
abandonment. No allocator activity occurred in the timed execution
loops. Construction, checkpoint capture and recovery have separate costs.

## Preparation and memory

Validation and lowering each ran once per model per process. Init
is the median worker setup. All times below are ms at a million claims.

| Phase | M2.3 | M2.5a | M2.5b |
| --- | ---: | ---: | ---: |
| Permuted validation | 290.18–292.08 | 289.46–289.52 | 291.64–294.39 |
| Permuted lowering | 153.29–153.35 | 150.53–150.69 | 152.52–155.09 |
| Permuted init | 0.529–0.532 | 0.530–0.536 | 0.527–0.537 |
| Refused validation | 200.93–201.63 | 199.98–202.08 | 199.92–203.20 |
| Refused lowering | 103.64–103.81 | 102.13–104.83 | 103.70–105.21 |
| Refused init | 0.517–0.518 | 0.509–0.512 | 0.505–0.513 |

Calendar validation records whether adjacent instants ever coincide
during the existing order check. Lowering compares the last request
with the first notice once. Rebuilding the plan recomputes both facts.
On this target SchedulePlan grew from 32 to 40 bytes. SettlementPlan
includes it and grew from 184 to 192 bytes in total. The run handle
remained 480 bytes from M2.5a, up from 432 at M2.3.

Across all 57 storage configurations, run allocation counts, requested
bytes and live heap matched. Refused and Permuted each retained
200,000,032 shared heap bytes and 4,127,050 bytes in six allocations per
run. Funding init retained 813,454 bytes serial and 4,813,422 wide
after 33 and 35 allocations respectively, unchanged from M2.5a. Peak
working set including model construction, sampled at 10 ms intervals,
was at most 730,230,784, 730,259,456 and 730,402,816 bytes for storage
in revision order. Funding peaked at 73,052,160 and 73,031,680 bytes.

## P09 decision

Keep one atomic scheduler. Permuted benefits from two independent
facts. Strictly disjoint request and notice windows avoid a scattered
route read for every payment. A fully pending suffix with its last
route due now needs no bitmap walk to discover its extent. Equality
of request and notice times still requires a check on successful
payment. Holes retain the indexed successor search. Neither shortcut
changes which notices are issued, read or retried.

Accept the remaining cost for this revision. Relative to the fastest
M2.3 median, the slowest M2.5b median at a million claims adds at most
2.13 ns per Refused batch, 2.69 ns with retry and 3.17 ns per Serial
batch with retry. For the standalone queue the largest observed excess
was 8.16 ns for a first batch of 32. These bounds apply to the measured
medians only. Cheap events and short runs are still sensitive to fixed
costs. Empty advance state requires constant work per batch independent
of the number of offers. A second scheduler would duplicate ordering,
abandonment and publication rules to optimise those cases. The shared
path retains atomic principal posting, improves large permuted and wide
workloads and needs no additional worker state. Rerun these controls
before adding another event source.
