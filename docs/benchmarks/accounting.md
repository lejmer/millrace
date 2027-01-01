# M2.5a accounting transaction measurements

The [accounting finding](../reviews/m2.md#1-accounting) exposed split
publication below the scheduler. Compare the same plans and workloads
before and after moving the loan book into its ledger. The control is
[5248dcd](https://github.com/lejmer/millrace/commit/5248dcde8e9793324ca20cdab11531fcb16c4ca1).
Use the revision introducing this note for the candidate.

```sh
cargo bench --locked -p millrace --bench funding
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench storage
```

Windows x86-64 MSVC, Rust 1.100.1, Intel Core Ultra 9 275HX. One
worker, process affinity mask 4, system allocator instrumented by the
locked stats_alloc 0.1.10 via local source override. Built with
`--no-run` and ran each release binary directly. Each range spans two
process medians, seven timed samples per process after warm-up.
Alternated control and candidate, running the three probes sequentially.
Excluded a pair of overlapping runs during development. Outside load
and cache state were uncontrolled. Timings are wall time and do not
establish tail bounds. PeakWorkingSet64 was sampled every 10 ms and
includes model construction.

## Storage and work

The 64-bit run handle grew from 440 to 480 bytes. Each ledger contains
the two buffer descriptors. The runtime's optional draw allocation
shrank by 48 bytes including the redundant plan reference. With offers,
the net change in handle plus requested live heap is minus eight bytes.
Without offers the cost is 40 bytes per run, independent of population
and history. All 57 ordinary storage cases matched setup allocation
counts and bytes, including concurrent live runs.

The [funding workload](funding.md#work-and-checks) retains the same
18,000,448-byte shared plan at 100,000 offers. The serial case went
from 813,502 to 813,454 private heap bytes in 33 setup allocations,
the wide case from 4,813,470 to 4,813,422 in 35. No allocator traffic
during execution or retry. The [payload bound](../design/storage.md#scheduled-advances-in-m24)
remains 16 bytes per simultaneous offer plus one funded bit per rule
rounded to whole words, excluding payment scratch. Reset clears a
length. Staging visits each due draw once, publication each approval
once. Payment reconciliation retains its sorted or grouped cost.
An aborted draw never requires a copy or a scan of all accounts.

## Funding

Microseconds at 100,000 offers, with identical outcomes, final checkpoint
bytes and replay checks between uninterrupted and restored retry paths
within each run. Setup excludes compilation. Restore reconstructs the
cut immediately before approval. Serial and wide use different calendars.

| Phase | Control | M2.5a |
| --- | ---: | ---: |
| Serial init | 133.30–142.60 | 130.20–132.40 |
| Serial restore | 376.70–392.30 | 369.70–376.50 |
| Serial suffix | 10,845.30–11,044.90 | 9,815.10–9,942.10 |
| Serial retry | 15,062.80–15,204.40 | 14,667.50–14,792.30 |
| Wide init | 222.10–232.40 | 215.30–228.10 |
| Wide restore | 2,680.40–2,865.20 | 2,680.00–2,751.30 |
| Wide suffix | 2,564.80–2,662.20 | 1,591.30–1,645.50 |
| Wide retry | 3,206.70–3,564.60 | 2,310.80–2,374.90 |

## Ordinary settlement

At one million accounts the [sparse probe](../../crates/millrace/benches/settlement.rs)
took 21.09–22.07 ns per transfer versus 20.51–22.17 in the control.
With one abort per transfer it took 37.79–38.67 versus 37.40–42.48.
At 1,000 accounts the candidate took 20.31–20.61 ns without retry.
The highest observed working sets in bytes were 73,089,024 / 73,633,792
for funding, 103,583,744 / 104,128,512 for sparse settlement and
730,234,880 / 730,931,200 for storage (control / candidate).

Milliseconds to drain one million claims with one active run and full
[storage probe](storage.md#workloads) reads. Retry abandons the first
attempt at every instant.

| Case | Control | M2.5a | Control retry | M2.5a retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 25.24–25.99 | 26.11–27.28 | 42.80–43.31 | 43.60–44.24 |
| Sparse | 27.09–27.19 | 27.90–28.07 | 45.20–46.06 | 45.23–45.40 |
| Serial | 48.79–50.03 | 50.42–51.43 | 94.38–99.93 | 92.32–93.85 |
| Shuffled | 48.76–51.29 | 51.08–51.55 | 92.85–100.10 | 92.91–93.28 |
| Backlog | 52.12–52.42 | 52.44–54.07 | 99.39–101.75 | 100.98–101.09 |
| Burst | 41.25–42.03 | 41.79–42.34 | 73.95–74.38 | 75.07–76.15 |
| Permuted | 168.53–172.14 | 142.96–143.57 | 213.91–244.31 | 227.99–229.27 |
| Refused | 18.48–19.27 | 19.43–19.72 | 30.97–31.17 | 32.34–32.35 |
| Wide | 18.91–19.05 | 16.56–16.72 | 32.20–32.46 | 23.53–27.19 |
| Scatter | 31.12–34.50 | 29.10–29.13 | 49.62–50.61 | 45.25–45.74 |
| Mixed | 25.23–25.28 | 23.95–24.29 | 39.51–39.67 | 37.17–37.34 |
| Thin | 15.84–16.27 | 14.46–15.06 | 24.98–25.37 | 22.71–23.60 |
| Rejected | 13.50–13.56 | 12.21–12.36 | 21.79–21.91 | 19.42–19.54 |
| Gather | 22.55–22.81 | 20.54–20.60 | 37.78–37.80 | 32.72–33.21 |

## Decision and remaining costs

Keep the inline descriptors and the single exclusive ledger borrow.
An alternative with a separately boxed book and a publication flag
in the checked transaction kept the 440-byte run handle. It added
one setup allocation for funded runs. Two trial medians for Refused
were 21.53 and 21.82 ms and serial funding retry took 17.12–17.49 ms.
The chosen design also removes the need to keep a flag consistent with
approval scratch. The [funding tests](../../crates/millrace/tests/funding.rs)
exercise clearing that scratch on every staging route.

The funded suffix improved in both schedules. Several ordinary cases
still slowed down. In these samples Plain cost up to 2.04 ms more per
million claims, Refused up to 1.24 ms more and Refused retry up to
1.38 ms more, comparing range extremes. These are observed differences,
not worst-case limits. The additional length reset and approval checks
cost constant work per batch. These timings cannot isolate them from
compiler layout or machine effects. The gains on wider batches do not
offset an ordinary regression for a model that never draws.

Keep the atomic publication guarantee. Carry Plain, Sparse, Serial,
Backlog and Refused alongside Permuted and retry into
[M2.5b](../contributing/implementation.md#m2-architecture-review) for attribution
and recovery. The earlier M2.3 comparison remains open. No parallel,
tail latency or general throughput claim follows.
