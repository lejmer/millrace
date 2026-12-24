# M2.5f paired execution

**Decision.** Use two live projections for a short M3 decision pair.
Reuse a borrowed parent for many continuations of a substantial shared
history. Exact replay remains the recovery path and the reference for
the first difference. No persistent state cache or change to MRCP0001.

## Method

The [probe](../../crates/millrace/benches/pairs.rs) uses the 13-row
[fund fixture](../fixtures/rebalance.csv) and C7 calendar without a
scheduled check. Prepare the three fund outputs once at VM width one.
Each independent activation selects `two_lots` at 0.50% return. Changing
one share per lot to two costs one edit. The adjustment remains SEK 60,
lots fall from two to one and the order still exists. Calendar time
stays fixed until the changed-opening control. No random drivers.

```sh
cargo bench --locked -p millrace --bench pairs
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench storage
```

Windows x86-64, Intel Core Ultra 9 275HX, Rust 1.100.1 MSVC. Build
release binaries with `--no-run`, run separately with one worker and
affinity mask 4. The locked stats_alloc 0.1.10 came from a local source
override. Timings are elapsed time with allocator accounting, a proxy
for serial CPU cost. Poll process peak working set every 10 ms including
construction. Heap counts are requested bytes, excluding allocator
overhead and stack. One warm-up and seven timed trials per process.
Ranges span two process medians for pairs. Maximum samples below give
an indication of variation. Tail latency remains unmeasured. Clock granularity
was about 0.1 µs. Background load varied.

The new probe uses the full replay APIs in the same binary as its
reference. Ordinary controls compare [M2.5e](https://github.com/lejmer/millrace/commit/866e68841c97e86b74aae55dcb7d9d1da0162201)
with this change. Keep the two comparisons separate.

## Short decisions

| Phase | µs | Allocations + reallocations | Requested B | Retained heap B |
| --- | ---: | ---: | ---: | ---: |
| Compile calendar | 0.8 | 11 + 0 | 616 | 344 |
| Compile outputs | 2.6–2.8 | 11 + 2 | 5,184 | 2,280 |
| Prepare VM | 8.8–9.1 | 30 + 11 | 8,456 | 1,912 |
| Bind replay context | 0.7–0.9 | 0 | 0 | 0 |
| Start one run with 36 B journal | 1.9–2.2 | 44 | 3,184 | 2,816 |
| Two starts, edit, both activations, comparison and teardown | 11.6 | 100 | 13,584 | 0 |

One prepared plan serves both decisions. The last row reserves 68 B per
run. The slowest pair took 14.3 µs. Use the resulting comparison for
multiple observables. Creating it per candidate throughout a large
search would repeat 12 allocations and 7,152 B even without any history.
Defer owned explanations until a candidate needs inspection.

## Branching

Start the parent once. Seal one checkpoint. From that same checkpoint
either recover each child or copy the live state. Each child reserves
36 B for one more activation. Compare its subsequent checkpoint byte
for byte with recovery using the same child identity. Parent recording
and the additional activation allocate nothing after setup.

| Prior commits | Parent including start, µs | Seal, µs | Recover one, µs | Live fork, µs |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 1.9–2.3 | 0.1–0.2 | 2.6–3.1 | 1.9–2.2 |
| 1,000 | 681.6–810.2 | 7.9–9.3 | 694.6–799.6 | 1.6–1.7 |
| 10,000 | 6,330–7,376 | 67–77 | 6,416–6,513 | 1.6–1.7 |
| 100,000 | 64,387–82,461 | 1,032–1,324 | 62,931–72,699 | 1.6 |

At 100,000, the slowest seal took 1.52 ms and the slowest fork 2.2 µs.
Dropping the parent took 126–156 µs and the sealed image alone 97–117 µs.
Each dense entry uses four header bytes and four 64-bit words. The parent
holds 2,780 B plus its 36N journal reservation. The seal retains another
36N + 184 B in two allocations including the 144-byte envelope and 40 B
of shared ownership metadata. At 100,000 this is 7,202,964 B together
before any child. The point borrows the parent. There is no third copy
of its state. Each new seal copies the used journal and scans the state
receipt. Sealing at every fixed interval still copies a quadratic total
number of journal bytes over a growing history.

Hold the prefix at 10,000. Keep all K children alive through construction.

| K | Full recovery, ms | Live forks, µs | Live drop, µs | Calls full / live | Retained B either way |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 6.42–6.51 | 1.6–1.7 | 0.9 | 52 / 44 | 3,912 |
| 4 | 24.88–25.75 | 5.9 | 3.1 | 205 / 173 | 15,648 |
| 16 | 103.50–112.11 | 40.8–53.9 | 19.0–25.1 | 817 / 689 | 62,592 |

Each vector entry includes a 1,096 B run handle. Live construction
requests exactly the retained heap. Recovery requests another 776 B per
child. The vector itself costs one allocation. At K = 16 the live parent,
seal and children together retain 785,556 B, excluding shared plans and
inputs. The jump from four to sixteen children is larger than linear
in elapsed time despite linear allocation counts. No constant time per
child is assumed.

**Counterexample.** Reserve 65,536 rows while still selecting one. The
child now retains 9,506,487 B. An empty prefix costs 1.33–1.35 ms to
recover and 1.59–1.68 ms to copy. After 1,000 activations the figures are
2.06–2.12 and 1.59–1.60 ms. Live drop takes 0.42–0.44 ms. Both processes
peaked at 33,296,384 B across all cases. This is a whole-process peak,
including verification. The live path copies the full reserved input
snapshot and published buffers, and creates independent scratch. Prefer
right-sized buffers and fresh starts for wide, short experiments.
A branch point is opt-in. There is no workload-independent crossover.

## Comparing the same evidence

The first two timing columns ask for the first divergent committed record.
The last two ask for the same selected decision evidence after restoring
both final checkpoints or directly on the live publications. Checkpoint
creation and suffix execution precede timing. Compare the entire returned
value within each pair of columns. Add one changed commit after the prefix.

| Prefix | Full trace, µs | Shared suffix, µs | Restored decisions, µs | Direct decisions, µs |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 6.4–8.2 | 5.7–6.3 | 11.2–11.9 | 3.2–3.5 |
| 1,000 | 1,595–1,670 | 5.5–5.9 | 1,289–1,463 | 3.0–3.2 |
| 10,000 | 14,468–14,566 | 5.6–6.6 | 12,668–14,548 | 3.1–3.3 |
| 100,000 | 145,776–161,591 | 5.5–5.6 | 132,582–134,520 | 3.1–3.6 |

At 100,000 the slowest full and suffix comparisons took 183.44 ms
and 6.0 µs. The trace paths request 6,296 B in 86 calls and 5,560 B
in 84 calls respectively. Both release all heap before returning.
The decision paths request 14,264 B in 112 calls and 7,152 B in 12 calls.
Both retain 5,568 B for the owned comparison. All four costs exclude
the existing runs. The direct answer identifies the first changed
calculation, lot cost. The trace stops at the changed input.

Hold 10,000 prior commits and 1,000 further activations fixed. Vary only
where the edit precedes the activation, using one-based suffix positions.

| First change | Full trace, ms | Suffix, µs | Reported commit |
| --- | ---: | ---: | ---: |
| First | 14.50–14.78 | 5.1–5.7 | 10,001 |
| Middle | 14.74–15.27 | 699–758 | 10,500 |
| Last | 16.21–16.22 | 1,409–1,518 | 11,000 |
| Identical | 15.99–17.53 | 1,365–1,587 | None |

An identical assignment returns `UnchangedPremise` directly in 0.2 µs
without allocation. Only the trace checks agreement across the history.
The [mixed-commit tests](../../crates/millrace/tests/replay.rs) also
reconverge after a change, so comparing only the latest publication
would miss it.

## Invalidation and changed openings

No plan rebuild occurs for a child or the lot edit. Rebinding opening
cash or capacity reuses the plans but invalidates exact resume. Moving
the payment requires another calendar. Selecting only lots changes the
numerical plan. Changing a declared data revision alone also invalidates
resume. For each of these five contexts all 1,000 branch attempts failed
at the expected compatibility check without heap traffic. Context and
replacement plan construction precede the rejection loop.

Keep nominal revisions fixed and change opening payer cash from 8,000
to zero minor units. After 10,000 numerical commits, C7 changes at
commit 10,001. Both full comparison and fallback report that payment
and both opening values. Full took 27.14–30.17 ms and fallback
27.50–27.68 ms, each requesting 12,592 B in 172 allocations. This
includes replay to recover both pre-states. Skipping on matching IDs
or equal journal lengths would give an incorrect result here.

## Ordinary controls

Run the unchanged [deadlines](../../crates/millrace/benches/deadlines.rs)
and [storage](../../crates/millrace/benches/storage.rs) probes. The first
three rounds used old/new, old/new, new/old. Two extra storage rounds
used new/old, old/new to investigate refusal. One extra new process
started while opt-in tests were finishing. Keep its results in the
ranges. Values are ranges of process medians in ms for one million
claims, one run. Retry stages and abandons each batch before committing.

| Case | M2.5e drain | M2.5f drain | M2.5e retry | M2.5f retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 25.95–29.88 | 26.06–36.07 | 42.80–49.54 | 43.79–46.06 |
| Refused | 19.01–20.97 | 19.28–22.62 | 30.32–32.51 | 31.91–42.45 |
| Serial | 51.63–68.44 | 52.61–58.20 | 94.02–119.76 | 93.08–108.49 |
| Permuted | 76.17–80.95 | 77.70–81.64 | 146.54–157.38 | 142.52–165.10 |
| Wide | 10.17–14.91 | 9.77–12.89 | 13.98–18.36 | 15.03–19.99 |

Across all 57 configurations the live heap and setup allocation
statistics matched. The ordinary settlement handle remained 480 B.
Drains and retries had no heap traffic. Storage process peaks were
at most 730.93 and 730.38 MB. At 100,000 scheduled checks the deadline
journal and envelope remained 1,383,632 B. Peak working sets were at
most 44.65 and 44.15 MB respectively.

| Deadline phase | M2.5e | M2.5f |
| --- | ---: | ---: |
| Record, ns/check | 138.51–146.78 | 127.07–155.27 |
| Rebuild, ms | 12.39–13.22 | 11.08–12.58 |
| Full compare, ms | 32.88–34.98 | 31.10–37.21 |
| Reader inbox, ms | 23.60–24.10 | 21.90–25.84 |

## P09 decision

Refused deserves a separate check. Across five full processes per
revision the median of process medians rose from 19.52 to 20.73 ms for
drain and 31.75 to 33.85 ms with retry. The latter is about 2.1 ns per
batch or 6.6%. The slowest new retry median was 42.45 ms.

In isolated copies of both revisions, add an argument to the storage
harness that calls only `benchmark(Case::Refused, 1_000_000)` and
returns. Six runs each, three pairs in each order, gave retry ranges
of 30.26–37.17 and 30.45–47.74 ms and medians of 31.34 and 33.16 ms.
The last three pairs differed by at most 0.20 ms. The unchanged
`cargo bench --locked -p millrace --bench settlement_phases` probe
ran twice per revision in opposite orders. Without facilities the
200,000-iteration abort loop took 7.41–13.06 versus 7.37–7.48 ns per
attempt. With a due draw it took 19.93–20.14 versus 20.38–20.48 ns.
This isolates staging at a frozen deadline and cannot explain the
whole refusal sweep.

The observed retry penalty remains a risk. No branch work or extra
counter runs in ordinary settlement. These samples cannot isolate a
cause or bound deployment latency. Accept the measured trade-off for
this revision given the unchanged ordinary allocation profile, the
savings for repeated histories and the limited spread in the final
matched pairs. Recheck the full ranges and isolate refusal under
controlled load before adding an event source. Do not extrapolate
the long-prefix gains to ordinary settlement or short M3 decisions.
