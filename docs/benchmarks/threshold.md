# M3.1 threshold derivation

## Method

The [probe](../../crates/millrace/benches/threshold.rs) establishes the
first baseline for [symbolic queries](../design/expressions.md#threshold-derivation-in-m31).
The [compile control](../../crates/millrace/benches/compile.rs) also runs
on [be91a6d](https://github.com/lejmer/millrace/commit/be91a6da0cdf18057dd5c3839b2a5013165d0ce8).
It checks the existing compiler path after sharing binding facts. The
new pass is optional and runs outside compilation and simulation.

```sh
cargo bench --locked -p millrace --bench threshold
cargo bench --locked -p millrace --bench compile
cargo test --locked --release -p millrace --test threshold
```

Windows x86-64, Intel Core Ultra 9 275HX, Rust 1.100.1 MSVC. Build with
`--no-run` and run release executables separately with one worker and
affinity mask 4. The new probe instruments the system allocator with
locked stats_alloc 0.1.10 from a local source override. Measure elapsed
time as a proxy for single-worker CPU cost. Poll process peak working set
every 10 ms including model construction. No random drivers, execution
or export enter the derivation timings.

Report ranges of two process medians, seven samples per process after a
warm-up. Each sample averages 10,000 fund queries, 1,000 short chains,
10 medium chains, one long chain or 100 shared graphs. Time creation and
destruction separately. Check completion and allocation traffic on each
repetition. Reuse measures batches of 100,000 substitutions. These short
measurements have roughly 100 ns timer granularity per timed interval.
Background load varies. They do not establish tail latency.

## Results

The fund query selects the lot root, four background assignments and one
symbolic lot-size parameter. The graph has 17 expressions and nine inputs.
One-time validation took 23.9–33.4 µs, requesting 3,360 B. First derivation
took 17.8–22.8 µs including cold use of the pass. Subsequent queries
borrow the same selection. A two-step budget cannot hold both children
of the root guard, so the second case must report one open predicate.

| Workload | Steps | Derive, µs | Drop, µs | Allocations + growths | Requested B | Retained B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Fund | 12 | 1.229–1.262 | 0.045–0.047 | 2 + 0 | 2,656 | 1,408 |
| Fund, insufficient budget | 1 | 0.524–0.539 | 0.045–0.046 | 2 + 0 | 1,424 | 176 |
| 100 additions | 101 | 13.27–13.99 | 0.069–0.071 | 2 + 3 | 13,784 | 8,888 |
| 10,000 additions | 10,001 | 2,519–2,612 | 90.7–92.3 | 2 + 10 | 1,360,184 | 880,088 |
| 100,000 additions | 100,001 | 26,595–28,086 | 252–272 | 2 + 13 | 13,600,184 | 8,800,088 |
| 16 shared levels | 65 | 5.48–6.19 | 0.051–0.052 | 2 + 3 | 13,664 | 11,264 |

The two processes peaked at 42.34 MB including setup. Requested bytes
include net growth reported by the allocator. Retained bytes measure
the returned step vector, excluding its borrowed selection and background.
Transient allocator overlap during a resize is outside those counts.
At 100,000 additions validation took 21.77–22.27 ms separately. The
slowest individual derivation took 30.05 ms. The longest chain uses
an iterative traversal in both directions.

The [tests](../../crates/millrace/tests/threshold.rs) check the derived
predicate against 96 VM decisions, varying the minimum, wealth, price,
lot size, guard and return around exact boundaries. They also cover
invalid domains, aliasing, arithmetic failures, strict bounds, budget
exhaustion and separate demands on a shared operand. Substituting
admissible lot sizes 1, 2 and 3 into the derived affine bound took
42–43 ns per substitution with zero allocations. This measures only
the bound arithmetic. It excludes scenario validation and guard checks.

## Work and storage

For N selected definitions and inputs, B assignments and S retained
steps, scratch is O(N + B) and output is O(S). Each summary entry uses
48 B including its most recent step index. Each step uses 88 B. The
step vector starts with at most 16 slots and grows geometrically up to
the budget. The forward scan covers the whole validated selection even
when a guard later closes. Validate just the requested roots where
possible. Bounded inline indexes fall back to ordered maps. Allow
O((N + S) log(N + 1) + (N + B) log(B + 1)) work apart from the initial
selected-root lookup. No transitive dependency lists are copied.

The shared probe repeatedly constructs `max(v + 1, 1 + v)` using the
same previous v on each side. In an initial implementation without
reuse, 49 definitions exhausted 4,096 steps, retaining 360,448 B and
leaving the answer open. The final pass shares children only for an
identical operand, direction and affine boundary. The completed graph
uses 65 steps. This costs one extra word of scratch per operand. A
single previous request bounds the index cost. Alternating different
requests can still expand repeatedly. An explicit budget limits that
work and preserves the remaining predicates. This is a coverage and
storage improvement. The incomplete calculation is no timing baseline
for a completed answer.

## Existing path and decision

The unchanged three-output compile probe uses 10,000 warm-up iterations
and seven samples of 50,000 calls. Baseline controls bracketed the two
final runs. Both revisions retained 2,280 B of plan arrays.

| Phase | Before, ns | M3.1, ns |
| --- | ---: | ---: |
| Compile | 1,437–1,621 | 1,521–1,541 |
| Validate | 1,070–1,095 | 1,117–1,171 |
| Value facts | 113–114 | 117–122 |
| Lower | 299–318 | 305–319 |

Validation medians were higher in these two runs. An additional earlier
M3.1 control pair with the same compiler sources measured 1,073–1,105 ns
validation and 112–115 ns for facts. The intervening baseline measured
1,096 and 125 ns. Validation never calls the new pass. These data do
not isolate a regression or establish a speedup. Compile process peaks
were below 4.87 MB on both revisions.

Keep the bounded shared derivation. Derive once per fixed background
and query, then inspect its regions. Running this allocating pass per
population row or copying the evidence into each candidate subset would
lose the benefit. Measure new search costs and invalidation separately
in M3.2 before introducing any cross-query cache.
