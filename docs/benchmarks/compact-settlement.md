# M2.2.1b compact settlement plans

**A million scheduled claims without notices now use 152 MB for the plan
and 4 MB per run.** With two accounts the opening binding adds 16 bytes.
The old plan used 240 MB and each run used 24 MB. A million declared
notices still add 288 MB of reservations to every run. The separate
[M2.2.1c scheduling step](../contributing/implementation.md#m221-storage-and-computational-costs)
addresses those buffers.

## Method

The starting point is [43b2e9e](https://github.com/lejmer/millrace/commit/43b2e9ecd1e5916fed108f76136ce53931870e56).
Rerun the release probes on both revisions.

```sh
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench allocations
```

The [storage probe](../../crates/millrace/benches/storage.rs) retains the
[original workloads](storage.md#workloads), including the abort audit and
one warm-up followed by seven timed drains. The comparison uses a fresh
baseline on this host. Shuffled is an additional Serial case that permutes
notice IDs by stride 7,919 modulo claim count. It exercises unordered
validation without changing delivery times. Only the new revision contains
this case. All 36 configurations passed. Audit, retries, timed drains and
stable ID probes recorded zero allocator traffic.

One worker, Intel Core Ultra 9 275HX, Windows x86-64 MSVC, Rust 1.100.1,
system allocator, M1.3.6 local `stats_alloc` 0.1.10 override. MB is decimal.
The process peak working set sampled via Windows PeakWorkingSet64 was
857,247,744 bytes before and 729,075,712 after. The probe includes model
construction, validation, lowering and execution. Allocator counts measure
requested capacity. Untouched capacity need not be resident. The new
probe ran three more configurations, so total process CPU time
(23.16 and 24.83 seconds) cannot establish a speedup.

## Who pays for storage

Let N count accounts, K assigned readers, C claims, H declared notices,
Q calendar entries, I admitted inbox offsets, R payment requests and W
the maximum number of requests in a batch. All sizes below are measured
payload bytes on this target.

| Owner | Before | After |
| --- | ---: | ---: |
| Shared accounts | 32N including opening values | 16N + 8K |
| One experiment opening | Included above | 8N |
| Shared claims and notice routes | 96C | 40C + 48H |
| Shared payment requests | 40R | 8R |
| Shared calendar and inbox index | 96Q + 8I | 96Q + 8I |
| Run balances and paid status | 8N + 24C | 8N + 4C |
| Run posting and outcome buffers | 104W | 104W |
| Run pending and published notices | 288H | 288H |

Each run handle is 376 bytes outside these allocations. An opening owns
a contiguous column. Binding takes O(N) work, one allocation for a nonempty
column and no per-row allocation. Runs copy that column once. Charge
each additional live binding even when the plan is shared. With a reader
on every account, the account table plus one opening consumes the original
32N bytes. With no readers it consumes 24N.

The [slot layout](../design/storage.md#settlement-layout-in-m221b) retains
all stable IDs. A paid claim references the exact calendar delivery. The
time lookup needs one extra indexed read and no search after resolving
the claim. Each payment visits its calendar record to recover the original
IDs. The model exposes no dynamic payment requests yet.

### One million claims

Each cell gives before → after. Shared includes **one complete opening**.
Setup is median run creation time after binding. Drain is the minimum /
median / maximum over seven full runs, including policy inbox lookup.

| Case | Shared MB | Private MB | Setup ms | Prior drain ms | Compact drain ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Dormant | 96.00 → 40.00 | 24.00 → 4.00 | 6.43 → 0.82 | — | — |
| Unissued | 96.00 → 88.00 | 312.00 → 292.00 | 7.46 → 0.93 | — | — |
| Plain | 240.00 → 152.00 | 24.00 → 4.00 | 7.65 → 0.79 | 38.70 / 43.54 / 44.10 | 28.64 / 32.67 / 37.28 |
| Sparse | 240.00 → 152.48 | 26.88 → 6.88 | 7.22 → 0.83 | 35.27 / 38.75 / 45.32 | 31.11 / 31.59 / 34.35 |
| Serial | 240.00 → 200.00 | 312.00 → 292.00 | 7.59 → 0.87 | 97.73 / 103.82 / 109.52 | 92.88 / 95.55 / 98.58 |
| Shuffled | — → 200.00 | — → 292.00 | — → 0.87 | — | 84.96 / 93.20 / 106.06 |
| Backlog | 240.00 → 200.00 | 312.00 → 292.00 | 6.66 → 0.82 | 316.82 / 341.69 / 345.71 | 302.59 / 309.36 / 335.19 |
| Burst | 240.00 → 200.00 | 312.00 → 292.00 | 6.69 → 0.86 | 458.81 / 502.91 / 518.92 | 447.68 / 522.28 / 595.03 |
| Refused | 240.00 → 200.00 | 312.00 → 292.00 | 7.55 → 0.86 | 32.82 / 36.92 / 37.92 | 28.55 / 31.57 / 46.27 |
| Wide | 240.00 → 152.00 | 128.00 → 108.00 | 6.83 → 0.87 | 34.77 / 38.80 / 41.05 | 33.22 / 36.64 / 42.69 |
| Scatter | 272.00 → 176.00 | 136.00 → 116.00 | 9.87 → 3.17 | 57.96 / 58.61 / 60.24 | 53.15 / 56.75 / 73.43 |

Burst's median rose by 19.37 ms. Its ranges overlap. The existing heap
still removes, reinserts and removes the entire due set at one instant.
We retain the slimmer tables because they reduce private and shared bytes
even at full notice density. There is no established Burst speedup.
Recheck this case when removing the repeated heap work in M2.2.1c.

### Compiler costs

Validation and lowering are single observations in milliseconds on
prebuilt IR. Lowering includes releasing the validation result.
Binding is timed separately. Its allocation is outside compilation.

| Case | Validate ms | Lower ms | Bind µs | Compilation allocation calls |
| --- | ---: | ---: | ---: | ---: |
| Dormant | 20.51 → 21.26 | 43.48 → 30.68 | 2.9 | 2 → 2 |
| Unissued | 161.51 → 24.09 | 79.76 → 35.07 | 2.8 | 333331 → 4 |
| Plain | 167.07 → 168.27 | 213.56 → 128.80 | 2.4 | 8 → 8 |
| Sparse | 180.47 → 175.54 | 228.75 → 145.68 | 2.8 | 3341 → 10 |
| Serial | 346.26 → 208.60 | 241.25 → 135.32 | 3.2 | 333337 → 10 |
| Shuffled | — → 338.95 | — → 136.88 | 2.5 | — → 11 |
| Backlog | 364.61 → 226.53 | 232.43 → 131.98 | 2.5 | 333337 → 10 |
| Burst | 351.06 → 223.32 | 248.50 → 133.19 | 2.3 | 333337 → 10 |
| Refused | 340.72 → 259.18 | 247.16 → 139.88 | 1.9 | 333337 → 10 |
| Wide | 185.85 → 215.72 | 233.48 → 142.09 | 2.3 | 8 → 8 |
| Scatter | 331.39 → 393.46 | 439.69 → 297.05 | 12547.1 | 8 → 8 |

Serial compilation previously requested 439,237,224 bytes and released
199,237,160. It now requests 336,000,064 and releases 136,000,032. Shuffled
adds one temporary 16 MB allocation. Neither new case reallocates.
Strictly increasing notice IDs prove internal uniqueness in one pass.
At the first inversion or equality, the [checker](../../crates/millrace-type-checker/src/ledger.rs)
uses a single scratch vector twice. Sorting by identifier then claim
finds the earliest repeated use in O(C + H log(H + 1)) additional work
and O(H) space. Diagnostic order stays aligned with claim validation.
External identity and source checks still use the authored maps.
The temporary inbox list stores runs of different ports before sorting
and deduplication. Alternating ports can require O(H) entries.

Structural request validation now follows calendar slots in O(R) work
after locating the inbox range. Lowering still resolves account and
claim IDs by binary search. Request ordering uses the validated calendar
for time comparisons. This introduces indirect reads. Wide and Scatter
validation were slower in these observations. Their combined validation,
lowering and binding times fell. Profile ordering and group construction
again in M2.2.1d before retaining any additional index.

### Scaling

Median drain ns per claim for the same case at each size. A claim can
cause several batches. Each column gives before → after.

| Case | 1,000 | 100,000 | 1,000,000 |
| --- | ---: | ---: | ---: |
| Plain | 37.00 → 27.60 | 36.29 → 29.46 | 43.54 → 32.67 |
| Sparse | 41.50 → 30.00 | 37.87 → 32.06 | 38.75 → 31.59 |
| Serial | 99.50 → 84.80 | 105.56 → 90.72 | 103.82 → 95.55 |
| Shuffled | — → 85.20 | — → 92.12 | — → 93.20 |
| Backlog | 193.30 → 183.90 | 272.26 → 240.60 | 341.69 → 309.36 |
| Burst | 204.80 → 182.80 | 332.31 → 275.41 | 502.91 → 522.28 |
| Refused | 45.80 → 25.70 | 31.95 → 25.87 | 36.92 → 31.57 |
| Wide | 25.60 → 19.70 | 29.17 → 24.48 | 38.80 → 36.64 |
| Scatter | 36.00 → 27.90 | 47.59 → 40.74 | 58.61 → 56.75 |

At 100,000 claims, eight independent runs advanced in round-robin order
on one thread. The heap column covers all eight private allocations
together, excluding the one shared plan and binding.

| Case | Private MB | Shared MB | Prior drain ms | Compact drain ms |
| --- | ---: | ---: | ---: | ---: |
| Plain | 19.20 → 3.20 | 24.00 → 15.20 | 31.32 / 33.62 / 37.56 | 25.26 / 26.26 / 36.82 |
| Serial | 249.60 → 233.60 | 24.00 → 20.00 | 76.45 / 83.94 / 95.25 | 68.09 / 69.70 / 73.21 |
| Backlog | 249.60 → 233.60 | 24.00 → 20.00 | 333.93 / 364.27 / 405.18 | 329.41 / 359.58 / 434.85 |

## Stable account lookup and sparse posting

The [account probe](../../crates/millrace/benches/settlement.rs) varies
N with 1,024 claims, no readers or notices, and one transfer per batch.
For the baseline, add the same `lookup` function to the earlier probe
and call it with `lookup(&SettlementRun::new(&plan), count)` before the
retry loop. It makes 100,000 strided owner queries per sweep, including
10% absent IDs. Each cell below shows the median of seven sweep means
after warm-up in ns per operation, before → after.

| Accounts | Stable lookup | Stage and commit | Abort then retry |
| ---: | ---: | ---: | ---: |
| 1,000 | 10.16 → 12.90 | 34.77 → 33.79 | 66.21 → 47.95 |
| 10,000 | 16.55 → 16.59 | 34.47 → 29.69 | 59.96 → 46.19 |
| 100,000 | 32.73 → 27.03 | 32.23 → 26.66 | 57.52 → 47.56 |
| 1,000,000 | 152.65 → 103.03 | 37.21 → 31.45 | 62.89 → 53.32 |

At one million accounts the plan and opening retain 24,155,648 bytes
together, down from 32,245,760. Validation plus lowering changed from
29.34 ms to 26.07 ms. Binding the defaults adds 11.62 ms for a total of
37.69 ms. This extra pass checks all input identities and amounts. Pay it
once per opening. The run can then copy contiguous cash, with median
startup down from 2.70 ms to 1.99 ms. A one-off account-heavy run can
therefore cost more to initialise. Experiments can now vary openings
without recompiling. A future combined default binding path should
retain the same checks and ownership boundary.

Lookup times were variable. Three additional compact sweeps of seven
gave medians of 9.95–11.88 ns at 1,000 accounts and 97.98–165.20 ns at
one million. The stable-ID lookup remains logarithmic. A pre-resolved
account read stays constant time. No claim is made about individual
tail latency, hardware cache traffic, isolated resident peaks, true
parallel execution or future checkpoint size.
