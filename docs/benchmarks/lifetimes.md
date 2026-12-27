# M10.5d · institutional turnover

[Service contract](../design/institutions.md) · [Benchmark](../../crates/millrace/benches/market/lifetimes.rs)

```sh
cargo bench --locked -p millrace --bench market
cargo test --locked -p millrace --test institutions
cargo test --locked -p millrace-frontend --test production
```

Measured on Windows, Intel family 6 model 198, 24 logical processors,
one simulation worker, Rust 1.100.1, optimised with the instrumented
system allocator. Run the benchmark executable once to warm up, then
40 times alternating executable order against the same target from
`26c4636`. The control workloads are unchanged. Only the new executable
also runs the turnover cases. Times below are wall milliseconds, medians
unless indicated. The executable prints nanoseconds. The p95 is the
38th ordered whole-run observation, not an individual event percentile.

## Repeated contracting

One role advances one minor unit, repays, replaces its representative
and schedules the next cycle, four ticks per cycle. The first cycle and
the next advance precede timing. No random draws, no retained trace.
Vary the number of active mandates separately from the additional
loans on an independent desk. Seed each additional loan by a separate
delivery before starting the recurrent role. Compilation consumes the IR.
Initialisation covers Run construction. Neither includes warm-up.
Save and restore cover the cut after 10,000 timed cycles.

| Mandates | Extra loans | Compile | Init | Run | Run min–max | Run p95 | Save | Restore |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 0 | 0.113 | 0.002 | 19.17 | 15.33–28.97 | 25.39 | 0.012 | 0.018 |
| 10,000 | 0 | 2.518 | 0.128 | 19.00 | 14.92–26.71 | 24.45 | 0.126 | 0.340 |
| 2 | 1,024 | 0.120 | 0.083 | 19.30 | 14.28–25.92 | 24.53 | 0.027 | 0.047 |

All three runs sustained about 0.52 million cycles per second at the
median. All warmed intervals at 1, 100 and 10,000 cycles recorded zero
allocations, reallocations and requested bytes. The table gives net
live heap bytes from Run construction through each cut, excluding the
plan. It includes the queue high-water mark from the initial deliveries.
The last column gives serialized bytes at the three horizons. Variable
width counters grow with the tick, generation and serial.

| Mandates | Extra loans | Init allocations / requested bytes | Live at all cuts | Image at 1 / 100 / 10,000 |
| ---: | ---: | ---: | ---: | ---: |
| 2 | 0 | 16 / 1,320 | 5,106 | 289 / 309 / 323 |
| 10,000 | 0 | 16 / 321,256 | 325,056 | 40,287 / 40,307 / 40,321 |
| 2 | 1,024 | 16 / 240,516 | 276,592 | 6,211 / 6,211 / 6,225 |

Each cut checks generation, issuance count, live principal, cash,
resource consistency and the independent loan count. Advance the original
and restored runs through one more cycle and require byte-identical
checkpoints. The tests separately exercise failed publication, capacity,
refusal, withdrawal during pending settlement, seeded venue priority,
refinancing at capacity, repeated default, recovery, write-off and daily
stock and flow closure. Those failure paths are outside the timed cycles.

## Existing exchange control

Two recurring orders generate 10,001 fills with one unsettled at the
cut. Check balances, holds and pending count, restore, settle and compare
every trade between full memory and disk archive modes.

| Storage | Revision | Run | Min–max | p95 | Alloc / realloc | Requested bytes | Image bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full | 26c4636 | 18.03 | 15.08–26.79 | 24.06 | 29 / 26 | 1,970,344 | 260,371 |
| Full | M10.5d | 19.10 | 14.51–27.21 | 24.06 | 29 / 26 | 1,970,440 | 260,372 |
| Archive | 26c4636 | 47.83 | 35.14–103.24 | 78.30 | 30 / 2 | 5,664 | 388 |
| Archive | M10.5d | 51.38 | 36.76–96.26 | 87.23 | 30 / 2 | 5,760 | 389 |

The median of the paired time ratios increased 2.8% in memory and
3.4% on disk. The new build was slower in 25 and 23 of 40 pairs
respectively. These runs include scheduling and, for archives, filesystem
variation. The unmanaged path skips the venue lottery pass and allocates
no service journal. It does check the optional book and register state
during matching and publication. Measured additional allocation was
96 bytes per run and one serialized option tag per image. Accept the
observed overhead for a shared matching and commit path. The sample
does not establish an upper bound on CPU cost. Recheck the archive
tail on dedicated storage before setting a latency budget.

Windows peak working set over the final 30 pairs had median / maximum
63.61 / 63.96 MiB before and 65.05 / 66.61 MiB after. This covers the
whole executable including the 16,384-order sweep and the added workloads.
Phase-specific RSS, individual event p99, turnover teardown and multi-year
retention under full tracing remain unmeasured.

## Scaling and trade-offs

The immutable plan shares checked endpoints and a direct venue index.
A generation lookup is constant work. Servicing touches the relevant
FIFO prefix. Journals stage changed entries and reuse capacity.
Sorting k commands costs O(k log k). In a contested managed book,
identity comparisons also look up deliveries by binary search in the
batch. Each print fans out to its configured consumers. Register and
scratch storage scale with mandates, workshops, desks, peak live claims,
pending work and batch high-water marks. Retained history is additional.
Checkpointing serializes current registers, live claims, pending work
and retained history, including ordering the pending queue. Turnover
does not require a historical list of representatives or repaid loans.
