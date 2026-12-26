# M8 review follow-up measurements

[Implementation and trade-offs](../reviews/m8.md#follow-up-before-m9) ·
[Original probes](m8.md) · [Benchmark](../../crates/millrace/benches/research.rs)

## Method

```sh
cargo bench --locked -p millrace --bench research
cargo build --locked --release -p millrace-cli
```

Windows x64, MSVC Rust 1.100.1, Intel Core Ultra 9 275HX, 24 logical
processors, one worker, no affinity. Same system allocator and
`stats_alloc` regions as M8. Instrumented times below are median
milliseconds (min–max) for seven fresh processes after warm-up.
The baseline is [bd5760c](https://github.com/lejmer/millrace/commit/bd5760c92deeb0c414ee3d8a23ea727924235122).
The added history and arm probes first ran before the corresponding
changes. To reproduce them on the baseline, copy the respective functions
and fixture import from the benchmark, omitting the new distinct plan
count assertion. The history baseline was recorded separately. For arms
the retained pre-pooling binary already contained the new resolver,
which the arm workload does not use. Alternate the two binaries, reversing
order in each pair. The CLI comparison uses the retained M8 release
executable. The Windows test fixture fix changed only tests.

## Rule histories

Prepare N revisions of one global rule over the same effective interval,
available at successive ticks. Exclude fixture creation. For 1,024 lookups
vary the knowledge tick as `37i mod N` and check every selected revision.

| N | Build before | Build after | Lookups before | Lookups after |
| ---: | ---: | ---: | ---: | ---: |
| 16 | 0.019 (0.015–0.023) | 0.027 (0.019–0.203) | 0.101 (0.099–0.126) | 0.015 (0.013–0.025) |
| 256 | 0.185 (0.146–0.267) | 0.035 (0.026–0.040) | 1.487 (1.314–1.633) | 0.035 (0.023–0.052) |
| 2,048 | 11.824 (9.803–13.164) | 0.177 (0.138–0.236) | 10.966 (10.622–13.045) | 0.104 (0.056–0.250) |
| 8,192 | 215.716 (181.708–229.517) | 1.281 (0.882–1.700) | 45.592 (42.244–64.893) | 0.095 (0.062–0.133) |

At 8,192 revisions construction went from 8,198 allocations and 22 growth
calls to 8 and 11. Requested bytes fell from 418,528 to 328,867. Net
bytes added to the already allocated rule storage were 66,083 and
66,075 respectively. All lookups allocated zero bytes. At 16 revisions
setup requested 1,571 versus 1,296 bytes. The extra small-table setup
is acceptable for the indexed lookup and bounded overlap checks.
The measured case uses binary search by availability. A mixture of
effective intervals can still scan a matching history. Validation of
mixed selectors can store up to eight projections per active rule.
The pairwise correctness tests cover that path. These timings do not.

## Repeated policy plans

Use the same detailed economy, funding 400, common driver realisation,
full trace and response replacement after tick 4 in every named arm.
Observe settled volume at ticks 4, 7 and 11. Assert six for the baseline
and one or two for every treatment. The new implementation prepares
exactly two distinct plans. Each arm still runs and produces evidence.

| Arms | Prepare before | Prepare after | Run before | Run after |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0.258 (0.192–0.291) | 0.237 (0.215–0.402) | 0.306 (0.215–0.335) | 0.289 (0.235–0.422) |
| 32 | 0.945 (0.793–1.121) | 0.079 (0.065–0.297) | 0.547 (0.510–0.677) | 0.505 (0.416–0.665) |
| 128 | 3.547 (2.975–4.106) | 0.158 (0.126–0.261) | 2.451 (2.087–2.836) | 1.802 (1.585–2.173) |

At 128 arms preparation requested 124,409 bytes in 1,136 allocations
and four growth calls, down from 3,020,545 bytes in 23,044 and 258.
Net growth was 21,572 versus 1,476,925 bytes. This delta includes
the release of consumed scenario data. Evaluation requested 1,649,164
bytes with 9,806 allocations and 526 growth calls and retained zero
additional bytes on both versions. An earlier unpaired run showed a
slower evaluation median (2.045 versus 1.450 ms). The alternating
control did not reproduce it. Attribute savings to preparation and
storage. Distinct configurations still require separate compilation.

## Grids, checkpoints and controls

For two axes with N levels each, build `4(N-1)` predicates and evaluate
`x > y` over the full product. This measures the partition alone with a
direct Boolean callback. After one branch, persist and restore the
frontier with the same partition and revision. Check the visit count
and zero net bytes after releasing all owners.

| N | Partition | Save | Restore | Net partition bytes |
| ---: | ---: | ---: | ---: | ---: |
| 32 | 0.182 (0.140–0.191) | 0.012 (0.011–0.014) | 0.013 (0.011–0.020) | 20,400 |
| 128 | 8.473 (8.008–10.739) | 0.699 (0.623–0.924) | 0.638 (0.573–0.983) | 1,077,216 |

At N = 128 partition creation used 6 allocations and 25 growth calls.
Saving requested 98 bytes in one allocation and one growth call.
Restore requested 12,304 bytes in five allocations. Digesting the table
takes linear time in its packed size. Cursor storage grows with active
depth. Search output can still grow exponentially. The existing
512-premise control took 2.155 ms versus 2.148 ms. Independent scoring
of 65,536 decisions took 5.515 ms versus 5.661 ms. Both controls retained
the same allocation counts. Across the entire benchmark executable,
median peak working set sampled every 5 ms was 22,220,800 bytes
(20,783,104–23,494,656). Sampling may miss short peaks.

## CLI memory and replay

Save the following as `target/wide.mr` and run
`target/release/millrace study target/wide.mr Wide`.

```mr
module wide;
model AccountTest { in x: int; def ready = x > 0; out ready: bool; }
scenario S { model desk: AccountTest; }
query Wide {
    using S;
    domain desk.x in 0..65536;
    premise Positive = desk.x > 0;
    candidate Positive;
    target desk.ready;
    find minimal supports;
}
```

Time from launch through exit and reading stdout. Read peak working set
from Windows process counters. Compare seven alternating pairs after a
warm-up pair. The single support and count match with the summary now
printed last. Time fell from 76.37 ms (67.57–85.27) to 43.11 ms
(40.73–46.25). Median peak fell from 66,854,912 to 10,276,864 bytes.
These are whole-process costs including compilation. The retained
evidence changes from owned case maps to a packed partition and row
coordinates. The full-record API is still available.

The [credit job](../design/research.md) took 25.23 ms (22.31–26.63)
versus 18.88 ms (17.37–20.83). Peak medians were 7,954,432 and
7,815,168 bytes. This is an accepted startup cost for executable
identification and dependency evidence. The binary is read once per
CLI research invocation. Library workers never hash it. Verify the
digest externally and compare job fingerprint, rankings, selected cut
and observed gain across versions. All matched. Reports were identical
across repetitions of each build. CLI measurements include the final
localisation of support diagnostics. No isolated compiler peak,
dependent-block throughput or parallel scaling claim is made.
