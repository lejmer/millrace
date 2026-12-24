# M3 follow-up measurements

[Findings and decisions](../reviews/m3-followup.md) · [Original controls](m3-review.md)

## Protocol

Compare [M3 exit](https://github.com/lejmer/millrace/commit/c87cd63cbf36856467bff7d12233f6db70276666)
and this revision. Include [pre-M3](https://github.com/lejmer/millrace/commit/be91a6da0cdf18057dd5c3839b2a5013165d0ce8)
for deadlines. All times below come from this follow-up run. Windows
x86-64, Intel Core Ultra 9 275HX, Rust 1.100.1 MSVC, one worker pinned
to affinity mask 4. Use optimized builds, locked stats_alloc 0.1.10
from the local source override and no random drivers. Run executables
separately after building.

```sh
cargo bench --locked -p millrace --bench supports --bench experiments --bench constraints --bench requirements --no-run
cargo bench --locked -p millrace --bench allocations --bench deadlines --bench pairs --no-run
```

Wall time approximates serial CPU cost. Heap figures exclude stack
and allocator overhead. Process peak working set sampled every 10 ms
includes setup. Ranges span two process medians unless indicated.
The host had substantial timing variation. Do not compare absolute
latencies with the earlier review's run. For search, pairs of decisions
and mandates record one first call followed by 1,000 individual timings
per case. Time temporary teardown in repeated calls.

## Minimal supports

Same [candidate generator](../../crates/millrace/tests/reference/candidates.rs),
28 regions, exact arithmetic and complete derivation on both paths.
The dense path classifies every subset. The minimal path streams the
same minimal supports and uses one scratch stack. It skips work that
a complete classification must perform. No simulations or JSON.
First four-premise calls took 115–119 µs dense and 39–59 µs minimal.
Combined probe peak 7.10 MB.

| Candidates | Dense masks | Minimal visits | Dense µs | Minimal µs | Minimal p99 µs | Dense retained B | Minimal retained B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 16 | 15 | 15.2–15.9 | 14.6–14.8 | 24.6–25.7 | 4,672 | 4,480 |
| 8 | 256 | 47 | 14.9–16.6 | 18.4–18.9 | 36.4–36.8 | 9,280 | 5,312 |
| 12 | 4,096 | 79 | 60.0–65.5 | 21.9–22.5 | 39.4–39.5 | 70,720 | 5,376 |
| 16 | 65,536 | 111 | 727–746 | 25.8–26.1 | 40.1–40.6 | 1,055,296 | 6,976 |

At 16 candidates the two methods made 20 allocations and 12 growths
each. Requested bytes fell from 1,064,520 to 16,200. There were 26
minimal supports. With K candidates and R regions, the additional
frontier stores O(K) words. Visiting V branches takes O(V R) for
classification plus O(K R) per entailed branch to check deletions.
V can still be exponential. The fixture adds independently named
copies of access conditions. Its pruning ratio cannot be assumed
for independent numerical restrictions. Dense wins at eight here.
[All-mask tests](../../crates/millrace/tests/supports.rs) compare both
witnesses, emptiness and the resumed frontier separately from timing.

## Repeated paired decisions

Use the [experiment workload](experiments.md) on the open row with
two lot targets and a venue intervention. Ranges include all three.
One analysis and one prepared model, two live workers, one thread.
Validate and start once per design. Startup took 10.2–13.1 µs after
first calls of 46.2–114.8 µs, retaining 5,532 B. The first recorded
comparison allocated 7,256 B in nine calls. Drop of the scratch returned
all 7,256 B. Probe peak 5.28 MB.

| Pairs | M3 owned µs | Revised owned µs | Borrowed µs | Borrowed p99 µs | M3 requested B | Revised owned B | Warm borrowed B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5.5–8.8 | 5.8–8.4 | 5.7–7.4 | 7.4–8.9 | 8,176 | 7,256 | 0 |
| 16 | 93.8–121.1 | 100.5–130.2 | 87.7–111.2 | 197.6–1,456.1 | 130,816 | 116,096 | 0 |
| 128 | 838.3–902.5 | 765.3–965.5 | 723.2–860.5 | 2,393.4–3,111.9 | 1,046,528 | 928,768 | 0 |

Both forms replay and compare both decisions, check backgrounds and
look up certified regions. Owned calls allocate nine times per pair
instead of twelve. Warm borrowed calls allocate, resize and free zero
times. Scratch scales with the largest plan used, including full input,
step and output capacities. Explicit owned copies scale with the evidence
retained. Reusing the scratch avoids allocation traffic, with no reliable
bound on tail improvement. The separate [history probe](pairs.md) still
agreed with independent replay after continuation. At a 100,000-decision
prefix, direct latest evidence took 4.9–5.0 µs, retaining 5,568 B.

Encoding a captured pair into pre-sized storage took 18.8–24.0 µs,
p99 28.2–37.7 µs, zero heap traffic. The M3 control took 18.5–24.6 µs.
Both exported pair lines matched M3 byte for byte. Of six research lines
only the dynamic rejection changed. Capturing the physical row emits
reduced fractions for both assignments. The reader checks exact values,
IDs, supports and deletions. The rejection and abort probes measured
0.3–0.4 µs for encoding alone. Authority checks and capture happen
separately. Revocation checks are included in encoding.

## Source locations

The [constraint probe](../../crates/millrace/benches/constraints.rs)
uses sorted declarations, a pre-existing source string, a first call
then seven batches of 10,000, 1,000 and 25 constructions respectively.
The initial B-tree implementation at 4,096 sites retained 379,680 B
in 681 allocations and took 514–548 µs. The final source map consumes
a single pre-sized vector, sorts it in place and rejects duplicate
occurrences. Worst-case construction O(N log N), lookup O(log N).
One allocation, no growth, 48 B per site. Source text excluded.

| Sites | Median µs | Retained B |
| ---: | ---: | ---: |
| 1 | 0.069–0.085 | 48 |
| 128 | 1.689–1.718 | 6,144 |
| 4,096 | 47.88–58.03 | 196,608 |

Adding locations to every plan would charge headless and generated
models for source data. The optional map stays with the frontend.
Joint bound checks index a canonical operand or operand pair per
unconditional restriction. With B distinct keys, the table uses O(B)
space and O(log(B+1)) work per restriction. The checked fund still
retains a 3,392 B plan. The larger keys added 176 requested bytes to
the checked compilation on this model.

## Small activations and fault handling

For up to four input columns use stack views. For one output lend the
destination directly. The old wide buffers remain in place above those
widths. A dense one-row snapshot copies one element per column. C7 setup
went from 26 allocations requesting 1,046 B to 23 requesting 918 B.
Both versions have zero hot allocation traffic. The million-row fund
still occupied 226,052,592 B at full result capacity. The allocations
probe checks dense, sparse, partial, failed and corrected activations.

Use [the C7 control](m3-review.md#small-scheduled-decisions) with
100,000 deadlines. Compare four processes per revision with seven
timed sweeps after warm-up. Order M2/M3/new, new/M3/M2, M3/new/M2,
M2/new/M3. The revised probe also isolates the verified four-instruction
kernel before timing the unchanged whole workload. Success took
58.66–62.45 ns per call, overflow 38.63–43.27 ns. Both include layout
validation and gather. Only success publishes. A separate experimental
straight-line interpreter gave 158–169 ns per full check in early
runs and was discarded. Final deadline peak approximately 45 MB.

| Revision | Median of process medians ns/check | Range ns/check | Failure + abort + commit ms |
| --- | ---: | ---: | ---: |
| Pre-M3 | 152.22 | 140.02–158.74 | 31.59–36.98 |
| M3 exit | 154.65 | 148.92–160.15 | 29.39–35.61 |
| Revised | 148.48 | 139.49–163.78 | 29.20–35.50 |

The earlier deadline loss did not persist at the centre of this
comparison. Ranges overlap. These samples cannot establish a stable
speedup or a tail guarantee. The [mandate](requirements.md) still adds
work. Dense unrestricted medians were 353–379 µs vs 417–443 µs for the
same 1,025 rows checked. First-row refusal took 4.2–4.5 µs, final-row
refusal 402–465 µs and corrected retry 403–425 µs. All were allocation
free. The worst checked dense p99 was 2.37 ms. Preserve exact checks
and ordered publication. Remeasure before changing worker density.
