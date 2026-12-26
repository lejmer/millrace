# M10 review measurements

[Review disposition](../reviews/m10.md#follow-up) · [Host guide](../design/host.md)

The [initial host](https://github.com/lejmer/millrace/commit/2d9e7e3565fa6b81082f1debe8027dbb76aa44b5)
provides the [original measurements](m10.md). The comparisons below
use paired paths in the same release build. Both live readers now decode
the cursor and count records from the actual response bytes. Compare
them within this run. The old timer omitted that decoding work.

```sh
cargo bench --locked -p millrace-host --bench observation
cargo build --locked --release -p millrace-cli
python -B clients/python/host_probe.py
```

Windows x64, Intel family 6 model 198, 24 logical CPUs, Rust 1.100.1
MSVC, one controlling client, one revision executor, no affinity.
Run each executable once to warm up, then in seven fresh processes.
All sizes and variants run in fixed order except the alternating
explanation queries. Times are wall-clock medians with observed ranges.
Allocator figures from the [Rust probe](../../crates/millrace-host/benches/observation.rs)
use stats_alloc over System across threads. MB means decimal megabytes.

## Pulling every record

As in the original control, one signal arrives per tick starting at zero.
Run through N, no random input, two records per delivery, full history,
128 transitions per request, identical audit policy. Each mode starts
with a new host and prepared VM. Every mode checks the final checkpoint
against the no-reader result. Both live readers also verify 2N records.
The tree path constructs the public JSON value then serialises it.
The direct path serialises borrowed rows into reusable client storage.

| N | Build ms | Alone ms | Stalled ms | Tree ms | Direct ms |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 3.99 | 0.73 | 0.70 | 4.75 (4.17–6.28) | 2.10 (1.79–2.69) |
| 8,192 | 32.14 | 5.68 | 5.45 | 34.90 (34.45–47.81) | 16.17 (15.33–19.78) |
| 32,768 | 142.80 | 23.19 | 23.05 | 143.98 (140.55–150.99) | 64.73 (55.90–66.47) |

Build combines four runs per process and includes input serialisation,
binding and audit. At N = 32,768 the range was 137.46–148.65 ms,
104.44 MB allocated and 19.95 MB net live. The following counts are
for the control loop alone including any reads.

| N = 32,768 | Allocations | Reallocations | Cumulative bytes | Net bytes |
| --- | ---: | ---: | ---: | ---: |
| Alone | 33,293 | 568 | 9,577,460 | 6,678,402 |
| Stalled | 33,293 | 568 | 9,577,460 | 6,677,757 |
| Tree | 1,288,202 | 5,186 | 148,330,297 | 6,699,429 |
| Direct | 161,805 | 5,187 | 15,407,461 | 6,699,429 |

The gain comes from eliminating temporary values per row. Retained
history still scales with the workload. A stalled reader needs 0.057 ms
median for gap detection and a fresh snapshot at the largest size.
Peak process working set across the entire Rust probe including sparse
builds was 134.51 MB median (134.18–134.71), sampled at 5 ms intervals.

## One participant in a sparse population

Each actor owns one issued account. A single route addresses actor zero.
Read the last actor, check its balance and retain one cursor. The first
read builds two indexes shared by all runs on that revision. Each stores
one machine-word offset per actor plus a sentinel and one u32 per slot.
The cold cost is linear in actors, accounts and routes. Further reads
visit just the selected ranges. No participant means no directory.

| Actors | First read ms | Net first read bytes | 512 warm reads ms | Warm allocations |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 0.047 | 21,864 | 10.97 (10.03–15.31) | 55,808 |
| 8,192 | 0.134 | 165,224 | 11.52 (9.66–14.76) | 55,808 |
| 32,768 | 0.415 | 656,744 | 11.20 (10.18–12.95) | 55,808 |

Warm reads had zero net growth at all sizes. This establishes an indexed
baseline. An actor owning many accounts still pays for its full projection.

## Explanation latency and overlapping reservations

The [Python probe](../../clients/python/host_probe.py) runs two copies
of the fund through tick 12 over private pipes. Add either zero or 4,096
inert tick-zero deliveries to the same manifest for both copies.
Only the second has a tick-one checkpoint. Verify equal final image
digests and equal explanations apart from their starting offset. Warm
each query once and alternate which runs first in 51 pairs per launch.
The table reports median launch medians, their range, median launch
p95 (nearest rank) and maximum across all seven launches, in ms.
It includes transport, host work and Python decoding. It excludes build,
advance and checkpoint creation.

| Earlier deliveries | Start | Median (range) | p95 | Maximum |
| ---: | --- | ---: | ---: | ---: |
| 0 | Origin | 0.885 (0.743–0.962) | 1.128 | 1.853 |
| 0 | Image | 0.891 (0.746–0.977) | 1.098 | 1.721 |
| 4,096 | Origin | 2.162 (1.887–2.264) | 2.549 | 3.721 |
| 4,096 | Image | 1.398 (1.224–1.436) | 1.672 | 2.413 |

The benefit depends on skipped work. Validation and restoration read the
whole image, 350 or 98,170 bytes here. Tiny prefixes gave no clear gain.
The larger workload retained two runs and three checkpoints at a
reservation of 11,882,247 bytes. Four declaration edits each install
1,024 distinct experimental cases. Compare adjacent wide studies while
the runs and images remain live. Reservation reached 25,568,427 bytes
and fell to 16,950,475 after both releases. The remaining source, audit
and branch points stay addressable. The measured host peak working set
across the probe was 35.84 MB median (27.45–36.55), sampled at 10 ms
intervals. Short-lived peaks can escape sampling. The Python process is
excluded. These observations cannot establish an RSS ceiling or predict
multi-user contention. Neither probe times durable sync or storage failure.
