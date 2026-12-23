# Numerical storage and deadline checks

M2.2.1e compares [M2.2.1d](https://github.com/lejmer/millrace/commit/ea3b6cc38447f6e7326c66d4327e9e259b195cdc)
with the revision containing this note. Two changes have different effects.
Binding the C7 checker once removes 22 allocations per check in the previous
host. Keeping one set of committed row IDs saves 8 bytes per reserved
result position in every numerical run.

## Reproduction

Windows x86-64 MSVC, Intel Core Ultra 9 275HX, Rust 1.100.1, release,
one worker. The allocator probes use the instrumented system allocator
with the locked stats_alloc 0.1.10 source supplied locally.

```sh
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench allocations
cargo test --locked --release -p millrace --test reference -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p millrace --test bytecode -- --ignored --test-threads=1
cargo run --locked --release -p millrace --example settlement
```

For the baseline use the same deadlines bench, its Cargo registration,
the C7 scenario helpers and the capacity probe in
`tests/reference/allocations.rs`. In the old probe allow two IDs per
position (16 bytes) in the capacity assertion. Replace joint publication in the bench
and scenario with `run.activate(selection)` followed by `batch.commit()`.
Omit `check_retries` there because the old API cannot abandon a successful
numerical computation before publication. Keep the two host modes on
both revisions to isolate the effect of reuse.

## C7 deadline cost

The deterministic schedule has one check per second from 16:00. Due
amounts are `10_000 + i % 2001` in minor units. A payment of 5,000 at
index N/2 changes cash from 6,000 to 11,000. The simultaneous check sees
6,000. The policy receives one notice the next second.

Each timed sweep stages the settlement, reads the authorised balance and
mail, loads both inputs, executes the VM, publishes and checks the result.
Assertions cover cash, due amount, shortfall, identity, input evidence,
time, sequences and payment count. A fresh simulation binds and drops its
worker at each check and always publishes sequence 1. A reused simulation
advances its sequence throughout. After timing, verify the notice count,
empty queue and balanced teardown. Replay the last reused result for an
explanation outside the timer.

One warm-up and seven new sweeps per mode and size in each of five
paired processes, alternating revision order. Values are medians of
process medians in ns per check. Each sweep measures total elapsed time
divided by checks, so these distributions describe throughput.

| Checks | Fresh before | Fresh after | Reused before | Reused after |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 1,320 | 1,310 | 140 | 150 |
| 1,000 | 1,187.5 | 1,066.1 | 102.5 | 100.6 |
| 100,000 | 1,124.52 | 1,023.92 | 99.19 | 96.41 |

At 100,000 checks the reused process medians ranged from 97.72 to
101.25 ns before and 96.01 to 96.91 ns after. At ten checks they ranged
from 120 to 150 and 140 to 160 ns. A separate instrumented run at
100,000 gave 102.65 and 98.83 ns with sweep ranges of 97.94–115.65
and 96.61–101.57 ns. Reuse was already possible. Most of the difference
between the old and new example comes from moving setup out of the loop.

| Allocator region | Calls before | Calls after | Gross bytes before | Gross bytes after |
| --- | ---: | ---: | ---: | ---: |
| Queue alone | 6 | 6 | 62 | 62 |
| Queue and reused checker | 28 | 26 | 1,158 | 1,046 |
| Each fresh check | 22 | 20 | 1,096 | 984 |
| Each reused check | 0 | 0 | 0 | 0 |

The combined queue and checker retained 686 bytes before and 678 after.
In the separate run at 100,000, median setup took 3.8 and 2.5 µs.
Single observations for schedule compilation were 19.03 and 15.39 ms,
expression compilation 9.0 and 5.1 µs and checker preparation 15.2 and
6.8 µs. Cold measurements vary substantially.

A further pass on the new runtime forced checked subtraction overflow,
discarded a successful stage and retried to commit at every deadline.
100,000 such triples took 23.73 ms once with zero allocator traffic.
The integration test also abandons a joint attempt without running a
destructor, resets the worker, verifies prior evidence and retries a
bad sparse selection at delivery. The committed payment and notice each
occur once. Caller edits to live input columns survive an abort.

## Shared plan and VM

On this target an Expression IR record occupies 48 bytes, a plan input
88, operand 16, step 80, instruction 28 and source record 16. Keep the
typed domains, distinct use sites and diagnostic sources in shared
storage. None of these records scales with population or result capacity.
VM column descriptors borrow a plan input instead of copying it.
Straight-line code needs no skip table. Guarded programs retain constant
time skips, mask storage and typed register banks.

| Prepared workload | C7 | Fund |
| --- | ---: | ---: |
| Inputs / steps / outputs | 2 / 3 / 1 | 9 / 18 / 3 |
| Plan heap bytes | 432 | 2,280 |
| Instructions / bytecode heap bytes | 4 / 184 | 26 / 1,168 |
| Width / scratch payload bytes | 1 / 56 | 256 / 51,320 |
| Prepared heap bytes excluding plan, before → after | 896 → 544 | 2,552 → 1,912 |
| Preparation gross bytes, before → after | 3,320 → 2,968 | 9,096 → 8,456 |
| Allocation calls, before → after | 25 → 24 | 30 → 30 |

The first fund preparation in the paired processes rose from a median
33.6 µs (32.1–33.8) to 42.7 µs (39.5–46.0). To isolate this cost a
separate diagnostic loop prepared and dropped the same already compiled
fund plan 10,000 times per sample, passing plan and result through
`black_box`. After one warm-up, seven samples per process in five
alternating pairs gave medians of 3.94 and 3.86 µs per preparation.
The cold difference remains unexplained. Accept the measured additional
first-use cost for the smaller shared program. Preparation occurs once
per model and target, outside the deadline path.

## Population and evidence

For N fund rows, capacity C and width 256, retained heap fell from
`81N + 153C + 52,592` to `81N + 145C + 52,592` bytes in this fixture.
The constant includes worker and binding storage. Capacity covers 8C
bytes of IDs, 73C of committed inputs and 64C for two sets of typed
outputs. Keeping both output buffers protects the last publication
through late failures. A single ID buffer is sufficient because the
selection and population stay borrowed until commit.

| Capacity at N = 1,000,000 | Before, bytes | After, bytes |
| ---: | ---: | ---: |
| 0 | 81,052,592 | 81,052,592 |
| 17 | 81,055,193 | 81,055,057 |
| 1,000,000 | 234,052,592 | 226,052,592 |

At full capacity, setup above the supplied population requested
153,053,064 bytes in 31 allocations before and 145,052,960 in 29 after.
Binding consumes distinct columns from one ordered map, including the
case where several inputs refer to one column. For I inputs and D
distinct columns, lookup work is O(I log(D + 1)). After successful
evaluation, validating row bounds costs O(blocks) for dense selections
and O(A) for A sparse positions. Validation follows each successful
block to preserve error order even with a custom backend. Commit gathers
IDs and inputs in O(A × (D + 1)) without allocating. Discard skips the
gather and leaves the published buffer selected.

## Execution and observation

Million-row fund, one warm-up and five samples. Sparse samples average
256 activations of 17 positions. Compare the same outputs and ordering
across widths and against the scalar reference, including duplicate rows,
inactive paths and late errors.

| Width | Dense before, ms | Dense after, ms | Sparse before, µs | Sparse after, µs |
| ---: | ---: | ---: | ---: | ---: |
| 64 | 267.11 | 266.36 | 4.60 | 4.70 |
| 256 | 266.99 | 261.76 | 4.68 | 4.63 |
| 1,024 | 264.00 | 264.23 | 4.68 | 4.60 |

At width 256 dense times ranged over 263.89–269.58 and 259.54–266.07 ms.
Startup took 38.00 and 34.24 ms once. On 65,536 rows a late failure in
1,025 positions took 257.78 and 257.85 µs at the median of seven samples.
The 17-position sparse case there increased from 4.60 to 4.79 µs.
Sparse validation adds one bounded pass over the selected indices.
The results support the storage change without establishing a uniform
speed improvement.

At width 256 with 65,536 rows, one warm-up and 1,000 observations,
borrowed view p99 was 100 ns on both revisions. For position 6, median
and p99 explanation time went from 1,600/1,800 to 1,600/1,700 ns.
JSON export went from 3,000/3,400 to 3,000/3,200 ns. Repeated execution,
failure, borrowing and export into reused storage had zero allocator
traffic. An owned explanation requested 3,576 bytes in six allocations,
retaining 2,784 until dropped. Replay uses committed inputs even after
the live population changes.

Windows process peak working sets observed while polling every 10 ms
were 44,527,616 and 43,954,176 bytes for deadlines and 321,388,544 and
312,303,616 for allocations. These include fixtures and the new deadline
process includes the extra failure pass. The heap counts isolate retained
storage. Phase-specific resident peaks, individual deadline tail latency,
durable restore and parallel execution remain unmeasured.
