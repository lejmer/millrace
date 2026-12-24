# M3 exit measurements

[Architecture verdict](../reviews/m3.md) · [Performance contract](../design/performance.md)

## Reproduction and comparability

Use the revision containing this note and the last pre-M3 tree
[`be91a6d`](https://github.com/lejmer/millrace/commit/be91a6da0cdf18057dd5c3839b2a5013165d0ce8).
The M2 crate files and Cargo inputs matched that tree. For each revision
build optimized executables, then run each separately.

```sh
cargo bench --locked -p millrace --bench storage --bench settlement_phases --bench pairs --bench deadlines --no-run
# Additional probes on M3
cargo bench --locked -p millrace --bench requirements --bench supports --bench experiments --bench allocations --no-run
```

Windows x86-64, Intel Core Ultra 9 275HX, Rust 1.100.1 MSVC. One worker,
affinity mask 4, local source override for locked stats_alloc 0.1.10.
Elapsed time approximates serial CPU cost. No random drivers. Requested
bytes include growth. Net retention excludes allocator overhead and
stack. Peak working set polled every 10 ms includes setup. Ranges span
process medians unless labelled otherwise. See the [M2 pair protocol](pairs.md#method)
and [M3 timing protocol](requirements.md#method). Use the same binary
for both variants of each new M3 probe. Report short first calls
separately from steady measurements. Background load varies.

## What does enforcement cost?

Two final processes, one separate call then 1,000 observations each.
[Fund rows](../fixtures/rebalance.csv) repeated to 1,025, width 64,
three outputs, nine required uses sharing three checks. Compare with
the identical fund without those checks. Each abort sets the second
weight to 200% in just one row. Retry restores the original value.

| Activation | Median µs | p99 µs |
| --- | ---: | ---: |
| 17 sparse, unrestricted | 4.6–4.7 | 4.7–5.2 |
| 17 sparse, checked | 5.5 | 6.7–7.5 |
| Dense, unrestricted | 258.0–259.7 | 310.1–357.9 |
| Dense, checked | 304.3–305.3 | 359.0–380.5 |
| Abort at row 0 | 2.9 | 2.9–3.1 |
| Abort at row 1,024 | 302.5–305.7 | 327.9–397.5 |
| Retry | 304.4–305.4 | 361.4–366.8 |

Zero allocations and growths during all these activations. Dense checks
add 17.6–17.9% median time on this fixture. A late failure costs about
a full pass, a consequence of preserving first-fault order. The first
checked dense call after the sparse phase took 313.9–327.4 µs. Process
peak 5.13 MB. Compilation rose from 2.2–2.3 to 4.1–4.3 µs and retained
2,280 vs 3,392 B. Preparation took 4.3–4.4 vs 4.8 µs and retained
1,912 vs 2,292 B. Worker scratch rose from 12,848 to 12,896 B. Startup
retained 154,337 vs 154,385 B. Fixed proof compilation took 5.7 µs,
rejection 2.6–2.7 µs. See [the original measurements](requirements.md)
for the impact of the VM changes on the unconstrained fund.

## What grows with the number of premises?

The [search probe](supports.md) keeps 28 regions and varies independently
named premises. Two final processes, 1,000 timed calls after the first.
Every mask is classified, zero pruned. The four-premise case explains
two minimal supports with five deletion witnesses. No simulations are
prepared during search. The 16-premise case explicitly raises the budget.

| Premises | Masks | Median µs | p99 µs | Calls + growths | Requested B | Retained B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 16 | 10.1–10.5 | 15.7–15.9 | 20 + 8 | 12,936 | 4,672 |
| 8 | 256 | 12.9–13.0 | 15.0–17.3 | 20 + 10 | 17,864 | 9,280 |
| 12 | 4,096 | 52.4–52.8 | 69.7–71.0 | 20 + 10 | 79,304 | 70,720 |
| 16 | 65,536 | 540.5–540.7 | 668.9–701.2 | 20 + 12 | 1,064,520 | 1,055,296 |

First four-premise search 80.7–87.4 µs, process peak 6.52–7.09 MB.
Two optional witness indexes per mask account for 1,048,576 B at 16.
Budget before allocation. The independent enumeration checks in
[the tests](../../crates/millrace/tests/supports.rs) cover the fund
query and expanded lot domain. The larger probe measures scaling.

## How much work can pairs share?

The [experiment probe](experiments.md) adds closing the venue to the two
lot interventions. Use the same open row at 0.4%, one prepared width-one
VM, one analysis, two private workers. Each start recompiles once to check
compatibility. No recompilation or proof rebuild occurs per trial.
A changed binding revision or origin fails admission, even at equal
values. The [admission tests](../../crates/millrace/tests/experiments.rs)
exercise these failures separately from timing. Two processes, 1,000 timings per design and count. Median µs
per group, with p99 across the three designs. Each comparison includes
both activations, evidence, replay, proof lookup and teardown.

| Pairs | Lot → adjustment | Lot → lots | Venue → lots | p99 µs | Allocations | Requested B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5.7–5.8 | 5.3–5.4 | 5.0–5.2 | 5.2–6.6 | 12 | 8,176 |
| 16 | 84.9–87.4 | 85.4–86.7 | 80.1–82.0 | 99.6–113.0 | 192 | 130,816 |
| 128 | 684.1–698.5 | 681.1–697.8 | 642.5–659.9 | 729.0–931.6 | 1,536 | 1,046,528 |

Start 8.7–9.9 µs after first calls of 41.6–62.3 µs. Each start
retains 5,532 B from 96 allocations and four growths. Comparisons retain
zero after drop. First timed single pair after the example trial took
11.2–20.4 µs. Process peak 4.72 MB. Repeated evidence capture costs
linear allocation traffic even with constant live worker count.

Export into a reused, pre-sized byte vector. Exclude generation, file
I/O and parsing. All five paths use zero additional heap allocations
at these sizes. Larger evidence can require larger indexes and sinks.

| Record | Bytes | Median µs | p99 µs |
| --- | ---: | ---: | ---: |
| Fixed rejection | 539 | 0.3 | 0.3 |
| First-row abort | 452 | 0.3 | 0.3 |
| Open proof | 1,815 | 1.4–1.5 | 1.5–3.8 |
| Pair with warning | 19,685 | 16.3–16.4 | 20.3–21.7 |
| Pair without warning | 18,794–19,646 | 15.4–16.1 | 18.6–22.1 |

## Do earlier workloads still hold?

Run M2, M3, M3, M2 in that order. The first M3 comparison used
[`6eab6e1`](https://github.com/lejmer/millrace/commit/6eab6e1f2320d7510ee2cd0ce4c79cfc84ca9202).
The settlement kernels do not use the subsequent research exporter or
VM gather changes. The final VM probes below include both. One warm-up
and seven samples per process for the storage, pair and deadline
distributions. These short series cannot estimate p99.

### One million claims in one run

Use the [storage cases](../../crates/millrace/benches/storage.rs) with
unchanged delivery order, reconciliation, refusal and retry rules.
Times in ms per complete workload. Peak working set 730–731 MB across
the storage processes including larger capacities and multiple runs.

| Case | M2 drain | M3 drain | M2 retry | M3 retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 25.60–26.39 | 25.22–25.38 | 42.73–44.93 | 42.30–42.48 |
| Serial | 50.87–51.20 | 50.81–52.09 | 92.26–93.04 | 93.11–94.85 |
| Permuted | 73.35–74.77 | 73.54–73.64 | 135.79–139.34 | 137.37–137.72 |
| Refused | 19.09–19.38 | 18.39–18.61 | 30.41–30.47 | 30.30–30.91 |
| Wide | 11.49–11.51 | 9.73–11.55 | 16.95–16.97 | 13.35–16.91 |
| Mixed | 18.56–18.71 | 18.34–21.44 | 25.80–25.83 | 25.58–28.56 |

Mixed showed a slower process on both paths. The repeat was within
about 1.2% of the lower baseline. The independent no-facility abort
in settlement_phases took 7.42–7.74 vs 7.41–7.66 ns. Neither the
wide improvement nor the mixed loss was stable across these runs.
Keep the existing refusal and allocation guards. No general throughput
claim follows from the overlapping samples.

### Paired history and live decisions

Use [two_lots at 0.5%](pairs.md#method) for both forms of evidence.
Changing lot size halves the number of lots with the same two shares.
Short fresh pair medians varied from 10.5–11.7 µs on M2 and 10.1–13.9
on M3 over four additional processes per revision. For substantial
histories the final two M3 processes gave the following results.

| Operation | Live or suffix | Independent reconstruction | Retained B per result or cohort |
| --- | ---: | ---: | ---: |
| Explain latest after 100,000 decisions | 3.3 µs | 125.53–127.31 ms | 5,568 |
| Compare one new event after the same prefix | 5.7–5.8 µs | 137.34–137.97 ms | 0 |
| Construct 16 children after 10,000 decisions | 24.2 µs | 98.91–99.83 ms | 62,592 |
| Construct one empty-history child at capacity 65,536 | 1.50–1.52 ms | 1.31–1.32 ms | 9,506,487 |

Parent and seal excluded. For 16 children the live parent retained
362,780 B and the seal 360,184 B. Forking made 689 allocation calls
vs 817 for recovery. Direct latest evidence requested 7,152 B in 12
calls vs 14,264 B in 112 calls after recovery. Peak process 33.35 MB.
Use a trusted common cut for suffix comparison. Latest evidence alone
cannot detect a difference earlier in history. The probe checks the
first divergence against full replay, including 1,000-event tails with
no change or changes at 1, 500 and 1,000. It checks continued child
state against independently recovered state. A wide, empty history
still favours fresh construction.

### Small scheduled decisions

For 100,000 C7 checks with worker reuse the initial control measured
104.78–106.64 ns per check on M2 and 111.28–119.12 on M3. Four additional
processes each in order M3/M2/M2/M3 then M2/M3/M3/M2 gave 103.01–112.58
vs 111.88–113.05 ns. Their median process medians were 104.34 and
112.13 ns. Failure, abort and commit took 22.46–24.22 vs 23.78–24.47 ms.

Reopened the regression. Carry just the failing input and domain fault
out of gather. Construct the diagnostic after checking the valid prefix.
Three runs gave 110.19–110.86 ns. Inlining the interpreter, layout or
application separately produced 110.69–115.76, 109.67–111.42 and
110.22–112.02 ns respectively. Bypassing the root mask gave
113.47–116.97 ns. Discarded those specialisations. The compact error
path keeps the ordering explicit. The measurements do not isolate the
cause or establish a reliable improvement from that change.

Final two processes measured 110.86–114.33 ns and 23.42–25.83 ms for
the failure sequence, with zero hot allocation traffic and 44.20 MB
process peak. Relative to the follow-up M2 centre, the observed gap is
6–10 ns per check, about 0.65–1.00 ms per 100,000. Accept this measured
cost for the present workload to preserve one ordered implementation
of guarded checks and faults. This is a regression on an existing
workload, distinct from paying for the new fund mandate. Recheck before
increasing scheduled decision density. The separate allocations probe
also confirmed zero warm and retry traffic at width 64, with 226,052,592 B
total for the million-row fund at full capacity and a 313 MB process peak.
Parallel workers, other hardware and a live observer remain unmeasured.
