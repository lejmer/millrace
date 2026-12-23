# M2.2.1d ledger and transaction scratch

One million simultaneous payments between two accounts used **6.00 MB**
per run and drained in **14.29 ms**, including reading every outcome.
The previous run used 108.00 MB and took 28.84 ms. Scattering the same
payments across one million payees took 38.00 MB and 28.92 ms, down
from 116.00 MB and 45.86 ms. Narrow batches still use a sparse write set.

## Method

Compare [M2.2.1c](https://github.com/lejmer/millrace/commit/0a12d6689b1b697dbafa50890741a5d09527fa03)
with the revision containing this note. Build this revision's
[storage probe](../../crates/millrace/benches/storage.rs) against both
engines. For the previous slice API, use `black_box(*outcome)` in place
of `black_box(outcome)`. The [previous probe](conditional-scheduling.md)
only counted outcomes in timed runs. Its numbers are not a baseline for
full trace consumption.

```sh
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench allocations
cargo test --locked --release -p millrace --test settlement
```

Intel Core Ultra 9 275HX, Windows x86-64 MSVC, Rust 1.100.1, optimised
builds, one worker. Cargo used the local source of locked stats_alloc
0.1.10. No random drivers. Run each calendar through u64::MAX. One warm-up
then seven independent runs per mode. Times are medians, with observed
minima and maxima for large drains. Setup, drain and teardown are separate.
Retry first abandons each fully staged batch after reading its notices,
then restages and commits. Both modes consume all committed outcomes and
notices by value. These are batch latencies, not individual request tails.

For the sorting control, build a separate copy with the group selection
condition in [postings.rs](../../crates/millrace-accounting/src/postings.rs)
set to false and run just the wide cases. It uses the new decision storage
and request lookup while forcing the sparse fold. This is a measurement
control, not a production setting.

## One million simultaneous requests

Wide moves one unit per claim between two accounts. Scatter sends each
unit to a distinct payee in strided order. Mixed and Thin use the same
destinations but make every second or every hundredth claim affordable.
The others each cost more than the opening balance. Rejected starts with
zero cash. Gather sends one unit from each of a million payers to one
recipient. No notices are involved. Paid counts are 1,000,000, 1,000,000,
500,000, 10,000, 0 and 1,000,000 respectively.

Drain and retry in ms. Arrows compare M2.2.1c with M2.2.1d.

| Case | Previous drain | Sorting control | Grouped drain | Retry |
| --- | ---: | ---: | ---: | ---: |
| Wide | 28.84 (27.55–29.39) | 28.54 (26.55–29.49) | 14.29 (13.78–15.85) | 48.34 → 24.60 |
| Scatter | 45.86 (44.54–47.67) | 45.33 (41.65–49.96) | 28.92 (26.90–33.02) | 82.63 → 44.73 |
| Mixed | 32.11 (29.41–34.27) | 26.87 (25.38–28.05) | 20.83 (20.43–23.57) | 59.05 → 34.90 |
| Thin | 18.09 (17.23–19.03) | 15.51 (14.13–16.79) | 13.84 (13.40–14.26) | 30.36 → 22.20 |
| Rejected | 16.29 (14.75–17.96) | 12.05 (11.34–13.44) | 11.91 (10.43–16.80) | 26.17 → 17.79 |
| Gather | 44.49 (42.68–48.39) | 40.77 (39.99–42.55) | 19.97 (18.69–21.64) | 78.49 → 29.66 |

The grouping benefit is clearest when many requests pay. For Rejected
there are no postings to sort. The gain there comes from changes shared
with the control. A preliminary build read each delivery during staging
and again during outcome reconstruction. Rejected took 16.25 ms. Probing
the sorted request range and reading the calendar payload for the claim
ID avoided that extra sequential delivery pass.

The overflow check rebinds Gather with the recipient at i64::MAX and
retries the same failed instant eight times on one run. Median failed
stage at 1,000 / 100,000 / 1,000,000 claims was 12.6 / 2,204 / 29,432 µs
before and 4.3 / 476 / 7,220 µs after. At one million the new range was
7,116–7,585 µs. Every attempt returned the same account error. All
balances and outstanding claims, pending work, sequence and publication
were unchanged. Failure and retry made no allocator calls.

## Construction and memory

Validation and lowering are single observations in ms. Setup is median µs.
Private bytes include every reserved slot on the run heap, including
capacity unused by rejected requests.

| Case | Validation | Lowering | Setup | Private bytes |
| --- | ---: | ---: | ---: | ---: |
| Wide | 156.2 → 152.2 | 107.0 → 112.2 | 783.4 → 858.7 | 108,000,016 → 6,000,064 |
| Scatter | 305.4 → 318.1 | 246.0 → 265.9 | 2887.2 → 3088 | 116,000,008 → 38,000,032 |
| Mixed | 315.9 → 310.8 | 282.3 → 253.0 | 3058 → 3103.7 | 116,000,008 → 38,000,032 |
| Thin | 361.8 → 359.2 | 288.7 → 239.5 | 3130.9 → 2985.1 | 116,000,008 → 38,000,032 |
| Rejected | 349.4 → 314.5 | 279.2 → 242.4 | 2939.6 → 2992.8 | 116,000,008 → 38,000,032 |
| Gather | 192.2 → 201.6 | 161.2 → 151.4 | 2900.2 → 3052.3 | 116,000,008 → 38,000,032 |

Let W be the maximum number of requests and B the maximum number of
distinct claims due at one instant. Let N be the account count. The
[layout contract](../design/storage.md#posting-scratch-in-m221d)
gives the bounds and invalidation rules.

| Allocation | M2.2.1c bytes | M2.2.1d bytes |
| --- | ---: | ---: |
| Balances and settlement references | 8N + 4 per claim | unchanged |
| Two outcome records per capacity slot | 64W | 2W for statuses |
| Paid request copies | 8W | 0 |
| Posting scratch | 32W | 24N grouped or 32B sorted |

The grouped write set reserves 4N for candidate positions, 4N for
active slots and 16N for widened amounts. Only positions need initial
zeroing. The two active lengths are U, the number of touched accounts.
The sorted path holds 2P signed entries before reconciliation and U
replacements afterwards for P payments. It uses no account index.
Both decision buffers retain W slots until run drop. Each returned
outcome is still a 32-byte value on this target. The consumer controls
any retained projection.

With B > 1 and N ≤ B + 1 the plan's dense account slots are the group
keys. No second shared endpoint map is needed. This covers connected
transfer graphs and bounds the direct index by batch width. Larger
domains keep the sorted path. This capacity rule makes no assumption
about acceptance or the best timing crossover. The forced sorting control
used 38,000,016 bytes for Wide and 46,000,008 for Scatter. The measured
grouped cases used seven setup allocations versus six previously and five
in the sorting control. Zero traffic during staging, reading, publication
and abort. Teardown balanced setup bytes.

The plan adds one usize for B, computed in the existing validation pass.
No new heap allocation or sort occurs during lowering. Wide retained
152,000,032 plan bytes and a 16-byte binding. Scatter retained 168,000,016
and 8,000,008 respectively. Compilation requested 288,000,032 and
304,000,016 bytes respectively in eight allocations each, unchanged.
The run handle grew from 400 to 432 bytes. The entire storage process
used 31.52 → 28.00 CPU seconds including construction, checks and teardown.
PeakWorkingSet64 sampled every 10 ms was 730,488,832 → 730,103,808
bytes. This includes model construction and compilation. Per-phase
resident peaks were not measured. Reserved capacity and resident memory
are different quantities.

## Scaling and narrow batches

Median wide drain in µs for smaller populations.

| Case | 1,000 claims | 100,000 claims |
| --- | ---: | ---: |
| Wide | 48.8 → 5.4 | 2124.1 → 902.7 |
| Scatter | 25.9 → 9 | 3572.8 → 1433 |
| Mixed | 15.6 → 6.1 | 2421.7 → 1576.1 |
| Thin | 9.8 → 2.9 | 1102.1 → 665.6 |
| Rejected | 9.7 → 2.6 | 1097.7 → 531.4 |
| Gather | 28.7 → 8.3 | 3638 → 1183.1 |

The [narrow settlement probe](../../crates/millrace/benches/settlement.rs)
keeps 1,024 payments on two hot accounts. At one million accounts the
median was 23.54 → 23.54 ns/payment and 42.68 → 40.33 ns with retry.
Run storage was 8,004,200 → 8,004,130 bytes. The extra 34 bytes over
the balance and settlement columns cover a single pair and two decisions.
No additional population-sized index is allocated.

The earlier [notice cases](conditional-scheduling.md#one-million-claims)
also run with one million claims. Times in ms unless marked. Dormant
and Unissued have no requests and unchanged private capacity.

| Case | Previous drain | New drain | Retry |
| --- | ---: | ---: | ---: |
| Plain | 22.64 (22.52–25.32) | 22.66 (22.12–28.56) | 40.91 → 41.01 |
| Sparse | 26.86 (22.86–30.46) | 25.08 (24.42–26.25) | 41.23 → 41.91 |
| Serial | 50.75 (47.62–55.91) | 50.96 (46.39–54.13) | 92.25 → 86.24 |
| Shuffled | 47.76 (47.07–50.02) | 48.63 (45.74–49.82) | 87.33 → 85.18 |
| Backlog | 59.48 (55.33–62.29) | 52.02 (50.30–54.95) | 106.24 → 90.67 |
| Burst | 41.05 (39.38–42.90) | 41.25 (38.55–44.65) | 75.72 → 76.36 |
| Permuted | 100.51 (88.23–130.56) | 98.11 (93.60–103.05) | 150.63 → 151.35 |
| Gaps | 0.30 µs (0.20 µs–0.50 µs) | 0.40 µs (0.30 µs–0.60 µs) | 0.40 µs → 0.40 µs |
| Refused | 19.46 (18.36–21.81) | 17.54 (17.40–19.41) | 33.45 → 28.24 |

Eight live runs on one worker share the plan and binding at 100,000
claims. Times in ms for all eight.

| Case | Total private bytes | Setup | Drain | Retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 3200960 → 3200400 | 0.83 → 0.79 | 16.81 → 17.04 | 33.52 → 29.40 |
| Serial | 3302656 → 3302096 | 0.85 → 0.84 | 38.27 → 37.03 | 71.90 → 67.56 |
| Backlog | 3302656 → 3302096 | 0.76 → 0.88 | 37.41 → 38.72 | 72.26 → 70.90 |
| Wide | 86400128 → 4800512 | 0.90 → 0.78 | 18.32 → 5.71 | 26.87 → 9.81 |
| Scatter | 92800064 → 30400256 | 2.30 → 2.42 | 30.43 → 16.52 | 52.30 → 19.51 |
| Thin | 92800064 → 30400256 | 2.25 → 3.20 | 7.81 → 6.20 | 11.84 → 8.42 |

The eight-run Thin case shows the setup trade-off most clearly.
Initialising the direct positions costs O(N) once per grouped run even
when very few payments succeed. Setup increased by 0.95 ms, while
drain fell by 1.60 ms. The position table stays bounded by B + 1.
Small shifts in narrow drains go both ways. Avoid inferring a uniform
speedup from the wide cases.

## Work and correctness

For R due requests, grouping takes O(R + U) including selection, checks
and publication. Sorting takes O(R + P log(P + 1)). Reset and discard
are constant time. Trace iteration costs O(R) for all R outcomes.
Selection, outcome recording and claim publication can revisit requests.
Only accepted endpoints enter the write set. No balance scan occurs.

All 57 configurations check paid and refused results, balances,
outstanding claims, pending pressure, notice identities and order, and
abandonment before retry. The wide cases also assert U, including zero
for Rejected. Tests exercise both layouts on the same economic sequence
with extra idle accounts, mixed priority, stale positions, repeated uses,
forgotten attempts, widened sums and deterministic first errors. They
also inject unbalanced and negative writes. The exact guarantee here is
repeatable committed outcomes and retry. Durable checkpoint replay and
parallel workers remain outside this probe.
