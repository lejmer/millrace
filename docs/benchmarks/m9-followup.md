# M9 review follow-up measurements

[Review](../reviews/m9.md#follow-up-before-m10) · [Guide](../design/scaling.md)

## Controls

The starting point is [M9](https://github.com/lejmer/millrace/commit/c96b060ac7db287e9e51429777412f275b24d97a).
Each comparison below uses two paths in the same release build to
hold inputs, compilation and replay obligations fixed.

```sh
cargo bench --locked -p millrace --bench scaling --bench dynamics --bench allocations
```

Windows x64, MSVC Rust 1.100.1, Core Ultra 9 275HX, 24 logical CPUs,
system allocator with stats_alloc, no affinity. After a warm-up launch,
run the dynamics and scaling executables in that order in seven fresh
process pairs. Times are medians with observed minima and maxima. The
first column of each pair ran first, so allocator and cache warmth may
favour the second. Ranges do not establish production tail latency.
The OS process peak working set sampled every 5 ms was 283.13 MB
(283.02–283.48) for scaling and 63.19 MB (61.69–63.21) for dynamics.
These peaks include unrelated fixtures. Allocation traffic below is
phase specific. Preparation is outside activation and round timing.

## Editing a plan

The [scaling probe](../../crates/millrace/tests/reference/throughput.rs)
changes the first literal from one to zero in 2,048 independent exact
sums with two literals each. Compare the entire folded plan after a
fresh rewrite and after replacing the previous cache entry. Both paths
validate signatures, reindex live steps and build all output and origin
tables. The cache reused 6,142 of 6,144 constant analyses. The two
remaining steps are the changed literal and its sum.

| Fold | Time in µs | Allocations / growth | Requested bytes |
| --- | ---: | ---: | ---: |
| Fresh | 543.2 (524.1–746.9) | 10 / 2 | 978,920 |
| Reuse after edit | 498.8 (445.8–534.6) | 10 / 2 | 837,608 |

The ranges overlap. The new revision retains 726,854 bytes. Retaining
facts adds 147,456 bytes (24 per original step here), making 874,310
bytes in the cache. Only one revision survives. The clean flags cost
one temporary byte per original step on replacement. Matching by slot
is conservative under renumbering. Work remains linear for folding,
even for a small edit. Use standalone optimisation for one-off plans.
Ten thousand identity hits in the 18-step fund took 16.9 µs in total
(14.2–19.7) and allocated nothing. Replacing the fund with its rewritten
version took 8.1 µs (7.3–17.8). Neither figure includes source compilation.

## Uneven batches and memory admission

Select only the fund's shares output. Of 65,536 rows, the first quarter
have an open venue. Use VM width 256 and four threads for both cases.
Warm each team, time eight dense activations and compare every final
share count and instance with serial execution. Both use a shared
32 MiB cap. The team owns one scratch payload per partition. The
reservation conservatively covers three view arrays per partition.

| Partitions | Eight activations in ms | Reserved bytes | Allocation / growth calls |
| ---: | ---: | ---: | ---: |
| 4 | 37.32 (36.00–40.07) | 181,376 | 0 / 0 |
| 16 | 16.32 (12.99–21.82) | 725,504 | 0 / 0 |

The expensive quarter can now occupy all four threads. Extra partitions
also require more views, more forks and more scratch. Keep them optional.
For a separate control, the original three-output million-row fund at
width 1,024 took 262.01 ms (254.75–271.14) on one worker and 46.01 ms
(42.20–49.41) on eight. Both overlap [M9](m9.md) and report zero
allocation and growth calls. The new single guarded output is a
different workload and cannot be compared to that throughput.

The standalone [allocation probe](../../crates/millrace/tests/reference/allocations.rs)
also repeats all three outputs 32 times with distinct root IDs. At width
64, 1,025 positions, four threads and 13 partitions it reserved 1,113,112
bytes. After warm-up, 16 cycles of dense success, last-row overflow
and reverse sparse retry recorded zero allocations, growth calls and
deallocations. It verifies all 96 columns and exactly 33 publications.
A separate concurrency test exercises saturation, release and fallback.
Admission uses an atomic counter at team creation and release only.

## Checkpoint exchange

The [dynamics probe](../../crates/millrace/benches/dynamics.rs) retains
all deliveries and traces of one deterministic signal per tick. Start
both paths from the same cut through tick N−3. Advance through N,
including the last two deliveries. Compare the full candidate checkpoint
byte for byte with the published full-message control. The first request
that populates the worker cache is outside the measurement. Round timing
includes dispatch, worker restore, execution, save, reply and coordinator
validation. It excludes publication and any physical transport.

| Deliveries | Full request + reply bytes | Cached bytes | Full ms | Cached ms | Worker retained bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 65,028 | 1,178 | 0.519 (0.496–0.744) | 0.458 (0.443–0.506) | 32,469 |
| 16,384 | 1,140,232 | 1,186 | 7.79 (7.64–7.90) | 6.55 (6.11–7.22) | 570,069 |
| 65,536 | 4,843,030 | 1,204 | 32.86 (31.91–35.54) | 26.45 (25.72–27.15) | 2,421,475 |

Both paths made 19 allocations and three growth calls in each round.
At the largest size they requested 49,008,080 and 44,166,254 bytes
respectively. A worker retains one full image and constructs the next
before replacing it. The coordinator reconstructs new data directly
into the provisional image. The full restore and exact validation work
still scale with history. The byte reduction depends on long matching
regions. A large shift or a completely changed image can require a full
reply. No network speedup or general compression ratio is inferred.

At 65,536 deliveries, staging the cut, comparing bytes in the callback
and committing took 2.31 ms (2.16–2.53), two allocations, no growth and
2,421,544 requested bytes. No file sync or remote write was timed.
[Recovery tests](../../crates/millrace/tests/network/distributed.rs)
cover a refused save, retry, lost resident state, duplicate and damaged
packets and stale replies. The small M9 retry control still requests
12,606 bytes in 67 allocations and three growth calls. Reissuing and
computing the reply took 26.9 µs (23.9–34.1).
