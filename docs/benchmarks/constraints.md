# M3.2a constraint analysis

## Workload and method

The [probe](../../crates/millrace/benches/constraints.rs) times selection
of submitted lots in the fund. Each independently revisioned candidate
refers to the same guard, weight sum and upper bound. The selected graph
has 19 expressions, including two used only by the predicates, and nine
inputs. The stale case makes every use required and pins the last one
to a missing revision. The adjustment root has no uses. No random drivers,
input rows, numerical runs or exports enter these timings.

```sh
cargo bench --locked -p millrace --bench constraints
cargo bench --locked -p millrace --bench compile
cargo bench --locked -p millrace --bench threshold
cargo test --locked --release -p millrace --test constraints --test threshold
```

Windows x86-64, Intel Core Ultra 9 275HX, Rust 1.100.1 MSVC. Use
`--no-run` and start each optimized executable separately with one
worker and affinity mask 4. Poll peak process working set every 10 ms.
Elapsed time approximates CPU cost. The constraints and threshold probes
use stats_alloc 0.1.10 from a local source override. Requested bytes
include net growth. Retained bytes measure live heap after returning,
excluding the shared model. Drop restores the allocation balance.
These figures exclude transient overlap during resizing.

Report the range of two process medians, seven samples per process.
After a separate first call, each constraint sample times construction
and teardown of 10,000, 1,000 or 25 selections for 1, 128 or 4,096 uses.
Controls that skip candidates always run 10,000 times. Model construction
is separate. These are batch averages, with no tail latency claim.

## Results

| Uses | Analyze, µs | Reject stale last use, µs | Analyze calls + growths | Requested B | Retained B |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1.544–1.552 | 0.832–0.865 | 10 + 3 | 3,888 | 2,736 |
| 128 | 8.213–8.320 | 5.432–5.522 | 10 + 8 | 8,848 | 7,696 |
| 4,096 | 288.4–290.2 | 218.2–219.3 | 10 + 13 | 167,568 | 166,416 |

First analysis took 32.7–47.2, 24.2–25.1 and 366.8–374.3 µs respectively.
The stale case requested 2,352, 7,600 and 166,320 B with 6, 8 and 8
allocations plus the same growth counts. It retained no heap. Analyzing
the adjustment took 0.831–0.887 µs across all sizes with 1,904 B retained.
Validating submitted lots for execution skipped the candidate index and
took 1.250–1.295 µs with 2,528 B retained. The whole probe peaked at
6.68–7.24 MB including model construction.

The 4,096-use model took 833–849 µs to construct. A pilot with five
owned text fields per declaration took 21,894 allocations and retained
2,213,870 B. Allowing static metadata to borrow literals reduced this to
1,369 allocations and 1,843,992 B for the same model. The difference is
exactly five allocations per declaration including the nine fund bindings.
Generated text can still be owned and incurs its own storage costs.
A declaration occupies 208 B inline. Each resolved use takes 40 B and
borrows the predicate. The 1 and 128 use models retained 6,208 and
62,616 B respectively.

## Controls and decision

Compare with [c8d5d8b](https://github.com/lejmer/millrace/commit/c8d5d8bdcd6fe613485dcb6b21bc4586d7dc7c4b)
on the same unconstrained fund. The [compile probe](../../crates/millrace/benches/compile.rs)
warms up 10,000 times then repeats 50,000 times per fund sample. The
[threshold probe](threshold.md) uses 10,000 queries per fund sample.
The final change to diagnostic rendering and an extra regression test
came after measurement. None of the timed operations renders text.

| Operation | Baseline, µs | M3.2a, µs |
| --- | ---: | ---: |
| Validate three outputs | 1.060–1.064 | 1.082–1.095 |
| Compile three outputs | 1.437–1.486 | 1.437–1.447 |
| Derive the first lot | 1.191–1.212 | 1.205–1.257 |
| Two-step open query | 0.492–0.495 | 0.512–0.519 |

The larger input use record preserves the exact expression or constraint
revision for a direct read. This costs 16 B per reserved first-use slot,
raising single-root validation requests from 3,360 to 3,504 B. Accept
this cost once per selection. Three-output plans still allocate 2,280 B.
Threshold steps remain 88 B with two allocations and 1,408 B retained
for the full query or 176 B for the open query. The derivation now keeps
the budget inline. The open view borrows the step. The short controls
show a small increase in validation and open-query time. They do not
isolate a causal timing effect. No runtime validation cost is claimed.

For R roots, U scoped uses in the model, K selected uses, A catalogue
entries and D distinct reachable expressions and inputs, range lookup
costs O(R log(U+1) + K). Revision lookup adds O(K log(A+1)) plus
binding lookups. Each predicate has at most three operand edges.
The graph walk and typing cost O((D+K) log(N+1)) in the worst case
with N total declarations across the model's ordered indexes. Live
analysis storage is O(R+D+K), including the work stack, typed tables
and geometrically growing result vector. One resize can copy O(K)
records. Declarations remain shared across selections.

The provisional execution check for entirely inactive requirements
discards the extended graph and revalidates the original outputs.
This costs another output traversal and a temporary root list. It keeps
unused inputs out of plans. That path was tested for equality but not
timed separately. Revisit it with deferred checks in M3.2b. The probe
does not measure independent large predicate trees, dynamic checks or
support search.

The threshold suite compares 96 decisions with the VM. The constraint
suite checks plan equality, scope, permissions and revision failures.
Saving and resuming the settlement example in different processes gave
exact replay, zero shortfall and one new policy notice.
