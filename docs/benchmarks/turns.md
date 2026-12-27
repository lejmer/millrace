# From one start to 7,300 payments

[Source](../language/examples/turns.mr) · [Provider pins](../../examples/dynamics/turns.json) ·
[Language rules](../language/models.md#m8-handlers-and-links) · [Numeric control](circulation.md)

Run from the root with the pinned Rust toolchain and Python 3.10 or later.

```sh
cargo build --locked --release -p millrace-cli
python -B docs/benchmarks/circulation.py
python -B docs/benchmarks/turns.py
cargo run --locked --release -p millrace-frontend --example probe -- turns
cargo test --locked -p millrace-frontend --test handlers
```

## Economics and replay

One firm and one family start with 10 and 0 SEK. They take turns at
12-hour intervals. A turn always passes to the other owner, even on a
refused payment. Each chooses its regular amount if affordable and
otherwise requests its reduced amount. Their accounts and decision
counters are independent. There is one unit, one tick per second,
no draws, no other flows and one outstanding turn at each cut.

The [comparison](turns.py) aligns actors by name, checks delivery time
and payer, rebuilds cash from accepted postings and verifies the ledger,
nonnegativity, conservation and both counters. It compares every request,
recipient, acceptance and day-end balance with the separately wired
control. The [control check](circulation.py) also uses hand-worked cycles.

| Family regular / reduced | Days | Attempts | End firm | End family |
| --- | ---: | ---: | ---: | ---: |
| 4 / 1 SEK | 3,650 | 7,300 | 9 SEK | 1 SEK |
| 10 / 1 SEK | 3,650 | 7,300 | 2 SEK | 8 SEK |
| 4 / 4 SEK | 1 | 2 | 7 SEK | 3 SEK |

All paths agreed. In the last row the first wage gives the family 3 SEK,
so the request for 4 SEK is refused. Each run resumed after a wage
with the return turn pending and produced byte-identical JSON to its
uninterrupted execution. Compare checkpoints only within the same plan.
The [series controls](series.md) now compare daily exports with an independent ledger.

## Release observations

Windows x64, MSVC. Five quiet CLI runs per row, median wall milliseconds
with range, including startup, compilation and full retention. Checkpoint
size is measured separately. Both cases share the current engine.
The source program also checks contracts, reads a local account and
constructs the reversed event in the VM. The control wires the reply
directly in configuration. The difference covers all these costs.

| Days | Control ms | Source ms | Control checkpoint bytes | Source checkpoint bytes |
| ---: | ---: | ---: | ---: | ---: |
| 365 | 17.44 (15.49–17.67) | 17.42 (15.62–18.45) | 59,625 | 59,651 |
| 3,650 | 26.99 (26.05–27.13) | 30.74 (29.53–33.54) | 602,745 | 602,771 |
| 36,500 | 128.32 (120.86–133.18) | 165.12 (161.65–183.17) | 6,242,587 | 6,242,613 |

The [in-process probe](../../crates/millrace-frontend/examples/probe.rs)
uses the instrumented system allocator, 21 samples and required history
with no archive or trace. Compile starts with the standard workspace and
source snapshot, includes manifest decoding, queries and lowering, and
retains the simulation. Prepare creates the run and VM. Allocations,
cumulative bytes and net live bytes below come from the final sample.

| Phase | Median µs | p95 µs | Median drop µs | Allocations | Bytes | Live bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Control compile | 157.8 | 216.5 | 5.9 | 812 | 118,172 | 14,816 |
| Source compile | 286.8 | 331.1 | 17.0 | 1,729 | 284,740 | 24,762 |
| Control prepare | 1.3 | 1.8 | 0.5 | 23 | 2,524 | 2,524 |
| Source prepare | 1.2 | 1.5 | 0.5 | 27 | 2,996 | 2,996 |

After a one-day warm-up the same run advances repeatedly. Every sample
asserts zero allocations and reallocations during advancement.

| Days per advance | Control median µs | Source median µs | Source p95 µs |
| ---: | ---: | ---: | ---: |
| 1 | 3.0 | 3.5 | 3.6 |
| 100 | 299.9 | 329.1 | 367.4 |
| 1,000 | 2,538.8 | 3,277.3 | 3,308.9 |

Before inline account pairs and VM record reuse the same probe observed
7 allocations per control payment and 11 per source payment. The VM
recycles uniquely held records up to 16 fields and 256 total field
slots per active machine. Larger or excess records fall back to owned
storage. These limits bound pooled slots, excluding referenced values.
The wire sequence stays unchanged.

This measures a fixed two-owner loop. Queue depth and touched state are
constant. Work and full history grow linearly with turns. Fan-out costs
one delivery per link, and simultaneous batches can grow scratch. Scalar
routes currently copy the destination call and action metadata per link
and share the compiled kernel. Population layout, large payloads, peak
RSS, detailed compiler phase costs and archive throughput need separate
measurements. These timings do not estimate market throughput.
