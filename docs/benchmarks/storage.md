# M2.2.1a storage baseline

The [M2.2 engine](https://github.com/lejmer/millrace/commit/ea1d9e291b8401ba5c52f6cfbd8cc1655dcca6d1)
reserves **288 bytes per declared notice per run** even when there are no
requests. With a million claims, the shared plan retains 96 MB of claim
rows even when none declare a notice. These are separate costs. Fixing
one leaves the other intact.

See the [M2.2.1b comparison](compact-settlement.md) for compact tables
and the current probe. The commands below reproduce the original layout
at [43b2e9e](https://github.com/lejmer/millrace/commit/43b2e9ecd1e5916fed108f76136ce53931870e56).

## Reproduction

Run the [storage probe](../../crates/millrace/benches/storage.rs) from the
revision containing this benchmark. The engine is unchanged from M2.2.
Use the same probe and workload definitions for subsequent comparisons.

```sh
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench schedule
cargo bench --locked -p millrace --bench allocations
```

The first command produced the tables below. The other three give the
existing comparison workloads for [account count](../contributing/implementation.md#m22-verification),
[fixed calendars](../contributing/implementation.md#m21-verification) and
[VM and evidence storage](../contributing/implementation.md#m15-verification).

Rust 1.100.1, release optimisation, Windows x86-64 MSVC, Intel Core Ultra
9 275HX, one worker, system allocator and the M1.3.6 local `stats_alloc`
0.1.10 source override. The process used 22.64 CPU seconds and its observed
peak working set was 857,595,904 bytes including authoring and compilation.
MB means 1,000,000 bytes. Live heap bytes count requested capacity less
releases. They exclude allocator overhead, the 376-byte run handle and
stack variables. Unwritten reserved pages need not be resident.

## Workloads

Each case declares C claims in SEK, each worth one minor unit. The buyer
starts with C minor units except in Refused. Each scheduled request has a
distinct occurrence, delivery and claim. Requests normally arrive one at a
time at seconds 0, 2, …, 2(C−1). There is one payee except in Scatter.
All times use batch zero. There are no random drivers.

| Case | Difference | Peak pending notices | Largest due notice set |
| --- | --- | ---: | ---: |
| Dormant | No requests or notice declarations | 0 | 0 |
| Unissued | No requests, one notice declaration per claim | 0 | 0 |
| Plain | C requests, no notices | 0 | 0 |
| Sparse | Every hundredth claim, starting at zero, issues a notice one second later | 1 | 1 |
| Serial | Every claim issues a notice one second later | 1 | 1 |
| Backlog | Deliver all C notices individually at seconds 2C through 3C−1 | C | 1 |
| Burst | Deliver all C notices at second 2C | C | C |
| Refused | Serial declarations, zero opening balance | 0 | 0 |
| Wide | Plain requests all at second zero in explicit priority order | 0 | 0 |
| Scatter | Wide with C distinct payees in stride 7,919 order | 0 | 0 |

The audit sweep abandons the first attempt at each instant. It checks
queue position and sequence across abort, ordered request outcomes, actual
occurrence and delivery times, notice identities and order, peak pressure,
final balances, outstanding amounts and complete drain. All cases passed.
The benchmark also checks plan byte accounting, zero allocator activity
during audit and timed drains, and full release of run allocations on drop.

## Where the bytes go

On this build, let N count accounts, C claims, Q external deliveries,
I admitted inbox offsets, R scheduled requests, H notice declarations
and W the maximum number of requests at one instant.

| Owner | Retained heap bytes | Explanation |
| --- | ---: | --- |
| Shared plan | 32N + 96C + 96Q + 8I + 40R | Account and claim rows, deliveries, inbox index and request rows |
| Private committed ledger | 8N + 24C | Balances and optional settlement times |
| Posting and outcome buffers | 104W | Two 16-byte account entries, one 8-byte paid slot and two 32-byte outcome slots per request |
| Pending and published notices | 288H | One heap and two publication buffers of 96-byte delivery records |

These formulas describe the [plan](../../crates/millrace-execution-ir/src/ledger.rs),
[ledger](../../crates/millrace-accounting/src/ledger.rs) and
[runtime](../../crates/millrace-runtime/src/settlement.rs) on the measured
target. They are neither a serialisation format nor future size limits.

### One million claims

Validation and lowering are single observations from prebuilt IR.
Lowering includes releasing the validation result. The authoring model
is dropped before starting runs. Setup and drain measure seven fresh
runs after a warm-up. Setup reports the median. Drain reports minimum /
median / maximum wall time for the complete run, excluding setup, final
checks and teardown. It includes staging, publication, counting outcomes
and looking up the policy inbox. Empty drains have no useful timing.

| Case | Plan MB | Run MB | Run allocations | Validate ms | Lower ms | Setup ms | Drain ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Dormant | 96.00 | 24.00 | 2 | 17.78 | 39.72 | 3.09 | — |
| Unissued | 96.00 | 312.00 | 5 | 157.62 | 69.92 | 6.19 | — |
| Plain | 240.00 | 24.00 | 6 | 150.09 | 197.48 | 6.07 | 34.90 / 39.38 / 40.99 |
| Sparse | 240.00 | 26.88 | 9 | 171.84 | 204.50 | 6.33 | 34.43 / 37.48 / 40.26 |
| Serial | 240.00 | 312.00 | 9 | 302.34 | 217.45 | 6.10 | 86.96 / 89.12 / 95.02 |
| Backlog | 240.00 | 312.00 | 9 | 323.75 | 222.62 | 6.05 | 293.54 / 304.20 / 330.80 |
| Burst | 240.00 | 312.00 | 9 | 304.43 | 211.33 | 6.15 | 397.72 / 421.25 / 468.84 |
| Refused | 240.00 | 312.00 | 9 | 325.66 | 215.40 | 6.23 | 29.97 / 30.77 / 32.04 |
| Wide | 240.00 | 128.00 | 6 | 142.41 | 210.47 | 6.19 | 32.98 / 34.38 / 35.15 |
| Scatter | 272.00 | 136.00 | 6 | 313.23 | 402.06 | 9.16 | 49.82 / 55.18 / 60.33 |

Plain compilation requested 400,000,064 bytes in eight allocations and
freed 160,000,000 in three calls. Serial requested 439,237,224 bytes in
333,337 allocations and freed 199,237,160 in 333,332 calls. Neither
reallocated. Both retain 240,000,064 bytes. The [validation pass](../../crates/millrace-type-checker/src/ledger.rs)
builds temporary ordered sets of reserved occurrence and delivery IDs.
Compare bulk validation with those sets while preserving collision
diagnostics and their order. The counts cover compilation as a whole.

### Scaling and simultaneous runs

Each entry is the median drain time in microseconds divided by claim
count and converted to ns per claim. A claim can entail multiple batches.
Compare the same row across sizes. The workload differs across rows.

| Case | 1,000 | 100,000 | 1,000,000 |
| --- | ---: | ---: | ---: |
| Plain | 34.60 | 33.22 | 39.38 |
| Sparse | 36.50 | 34.38 | 37.48 |
| Serial | 81.60 | 89.41 | 89.12 |
| Backlog | 174.70 | 222.80 | 304.20 |
| Burst | 185.90 | 261.06 | 421.25 |
| Refused | 29.20 | 30.58 | 30.77 |
| Wide | 20.60 | 29.00 | 34.38 |
| Scatter | 28.90 | 42.11 | 55.18 |

Eight runs share one 24,000,064-byte plan at 100,000 claims. A single
thread advances each run one commit per round. The figures below sum all
eight runs and exclude the shared plan. This measures live multiplicity.
It makes no parallel speedup claim.

| Case | Run heap MB | Allocations | Median setup ms | Drain ms, min / median / max |
| --- | ---: | ---: | ---: | ---: |
| Plain | 19.20 | 48 | 4.99 | 28.16 / 28.34 / 31.95 |
| Serial | 249.60 | 72 | 5.00 | 70.95 / 72.50 / 79.31 |
| Backlog | 249.60 | 72 | 5.01 | 282.12 / 297.03 / 363.28 |

## Decisions for the next comparisons

- **M2.2.1b** must reduce shared bytes for Dormant and Plain, retain exact
  identities and demonstrate reuse with changed opening cash. Charge any
  separate initial data and side tables. Compare Serial validation traffic.
- **M2.2.1c** must eliminate the three full H-sized notice reservations.
  Compare Unissued, Refused, Serial, Backlog and Burst separately. Serial
  and Backlog have the same number of deliveries and commits but different
  queue depth. Burst also changes commit count. Check retry cost including
  any reinsertion of staged records.
- **M2.2.1d** must account for the 104 MB of posting and outcome capacity
  at W = 1,000,000. Compare Wide and Scatter alongside the original
  two-account probe. Charge retained precomputed groups to the plan.
- **M2.2.1e–g** must retain evidence and rerun the M1 numerical and
  inspection workloads alongside these measurements. Count any moved
  costs in the full experiment, including construction and destruction.

These measurements isolate settlement. They omit full VM integration,
single-event tail latency, per-phase resident peaks, true parallelism,
branching and durable replay. The audit checks observable effects and
selected queue counters. It cannot detect every hidden read or copy.
Add visit counters where representation changes can introduce scans.
