# M10.5a2.5 result dataset review

[Contract and commands](../design/datasets.md) · [Reader checks](../benchmarks/datasets.py) ·
[Process measurements](../benchmarks/dataset_cost.py) ·
[Allocation probe](../../crates/millrace-cli/examples/dataset_probe.rs)

## Architectural assessment

**Decision.** Proceed to M10.5a3. The projection preserves economic
commit order without introducing storage into the scheduler. Carry the
member identity and resource ownership rules into the next schema as
populations arrive. A physical slot alone cannot identify a member across
repacking. The existing dataset-local IDs are adequate for a pinned
singleton plan. They do not establish identity across different plans.

**Bounded work and memory.** Batching alone left one source of growth.
The Parquet writer retains metadata for every row group until closing a
file. This matters particularly when someone sets a small batch size.
The writer now requests a new part after 256 groups. A forced split at
28 rows per group reproduces all 7,300 payments across two files. Live
encoder metadata scales with active columns times at most 256 groups.
Inventory, checksums and publication paths still cost O(parts). CSV has
one receipt per table. Record buffers reuse capacity, so their high-water
mark depends on the widest row and the largest simultaneous transition.
Memory for the model, histories, outstanding messages, claims and trades
is additional. Export does not change any retention policy.

**Projection and extension.** A new encoder implements the file encoding
and batch writer interfaces. It has no call into a model or compiler.
Selection is resolved once. The writer validates typed rows and only
stores selected columns. Schema validation now rejects duplicate and
nullable keys. Unknown names identify the offending selector and a column
override alone no longer turns on every unused market table. Simulation
dependencies keep required definitions. Explicitly projected columns
retain primary keys. Keep any additional join columns needed downstream.
Rows are positional inside a producer. Checking types cannot catch
a swap of two same-typed IDs. Reference payments, auction and solution
tests therefore check actual values. A future schema change needs the
same semantic tests and a version decision.

**Correctness and isolation.** Failed obligations leave no committed
scratch. Full and compact runs reach the same checkpoints as their
respective uninstrumented controls. The auction fixture checks closing
cash, two fills, two settlements, the solution 97 and 6, and the high-bit
delivery identity. Its entire table inventory including hashes agrees
with and without retained tracing. The Python check exercises all eight
workflows, integer extremes, Unicode, escaping, nullable values, exact
fractions, unit-bearing values, independent checksums, unique keys,
column projection and equivalent CSV and Parquet rows. It joins a paused
simulation to its continuation and compares against uninterrupted rows.
Study exports also pin the restored and saved cursor hashes. A search
slice contains only newly found proofs.

**Failure boundaries.** Injected write and finish failures cannot produce
a manifest. A failed write poisons subsequent pushes. Two staged writers
targeting the same path yield one winner. The manifest is the final
publication marker. The mechanism does not guarantee directory durability
after power loss. Interrupted publication can leave incomplete files.
A saved checkpoint and a dataset are independent artifacts. A failed
command can have saved its checkpoint. Consumers must inspect the status,
coverage, hashes and source identity. A successful export of a partial
search or failed check does not imply a successful scientific result.

**Remaining scope.** Host permissions and paging are unchanged. Compare
exports the first differing case available from Host v1. A table does
not reconstruct hidden observations, unmeasured state, or an executable
checkpoint. The scheduled measurement series remain with M10.5e. The
research and study producers can still retain their own case sets.
Streaming rows to a writer does not change their search algorithms.

## Release measurements

Run from the root with DuckDB installed for the reader check.

```sh
cargo build --locked --release -p millrace-cli
python -B docs/benchmarks/datasets.py
python -B docs/benchmarks/dataset_cost.py
cargo run --locked --release -p millrace-cli --example dataset_probe
```

Measured on Windows x86-64, Intel Core Ultra 9 275HX, rustc 1.100.1
MSVC, one simulation worker. The control is the same executable without
output. This establishes the first baseline for the dataset feature.
Use the deterministic circulation example with two transfers per day,
no random driver, compact retention, no archived envelopes and no trace.
The 365,000-day stress input extends only the temporary synthetic account
authorities through the pending next wage. The original authority limit
correctly rejects the longer horizon. All variants for a horizon use
identical grants. The script compares the exact JSON reports including
the final state. The economic workload is unchanged by table selection.

Three fresh processes per cell, no discarded warm-up, warm build cache.
Times include startup, parsing, preparation, execution, encoding, file
sync and publication. Peak is the largest process working set across
the three repetitions. Bytes include the manifest. Payments includes
its required reference tables.

| Payments | Output | Min / median / max ms | Peak MiB | Bytes |
| ---: | --- | ---: | ---: | ---: |
| 7,300 | Control | 25.7 / 26.6 / 27.3 | 8.20 | 0 |
| 7,300 | Parquet | 58.4 / 61.1 / 63.8 | 12.89 | 94,290 |
| 7,300 | Payments | 38.7 / 40.3 / 40.3 | 9.23 | 11,580 |
| 7,300 | CSV | 68.0 / 71.7 / 72.5 | 11.70 | 2,655,735 |
| 73,000 | Control | 104.4 / 105.0 / 105.2 | 8.20 | 0 |
| 73,000 | Parquet | 195.7 / 196.0 / 196.1 | 13.98 | 701,692 |
| 73,000 | Payments | 126.5 / 132.6 / 156.9 | 9.41 | 29,972 |
| 73,000 | CSV | 244.2 / 245.0 / 248.7 | 12.00 | 27,122,346 |
| 730,000 | Control | 881.4 / 883.3 / 892.8 | 8.21 | 0 |
| 730,000 | Parquet | 1371.6 / 1450.1 / 1720.7 | 18.35 | 6,797,135 |
| 730,000 | Payments | 1232.3 / 1294.9 / 1305.7 | 10.23 | 216,834 |
| 730,000 | CSV | 2231.3 / 2374.1 / 2597.5 | 12.00 | 278,357,496 |

### Phase and allocation accounting

The Rust probe prepares a workspace before timing compilation. One
simulation compilation took 994 microseconds, 785 allocations and 122,371
allocated bytes. Each mode and size has one discarded trial and three
measured trials. The checkpoint after each trial must equal the control
byte for byte. Preparation includes opening the writers. Steps include
full batch flushes. Finish includes remaining batches, snapshots and
publication. The probe uses minimal metadata. Timings are separate from
the process benchmark. Allocator counts and cumulative requested bytes
below cover the steps only. Peak working set is measured separately.

| Payments | Mode | Median setup / steps / finish ms | Step range ms | Allocations / reallocations | Bytes allocated |
| ---: | --- | ---: | ---: | ---: | ---: |
| 7,300 | Control | 0.004 / 9.14 / 0 | 8.88–9.48 | 21 / 5 | 4,228 |
| 7,300 | Parquet | 2.27 / 12.21 / 24.97 | 12.07–12.43 | 307 / 688 | 10,129,945 |
| 7,300 | CSV | 3.32 / 14.46 / 34.91 | 13.03–15.12 | 78 / 641 | 3,027,743 |
| 73,000 | Control | 0.007 / 84.66 / 0 | 84.42–84.83 | 21 / 5 | 4,228 |
| 73,000 | Parquet | 2.38 / 134.35 / 29.05 | 132.91–136.66 | 11,321 / 2,766 | 449,998,069 |
| 73,000 | CSV | 3.40 / 193.37 / 47.55 | 180.70–213.11 | 82 / 648 | 3,158,910 |

The main Parquet cost is column encoding per group. With the original
numeric dictionary policy and the same part limit, 730,000 payments
produced 79,224,892 bytes in a median 1,690.2 ms at 18.59 MiB peak.
Delta binary packing reduces that file volume by about 91% for this
regular sequence. The trade-off is temporary allocation volume. At
73,000 payments the previous step phase requested 137,426,049 bytes.
The new encoder requests about 450 MB cumulatively, including the
Parquet 57.3.3 delta encoder's 1 MiB initial bit-writer capacity per
integer column chunk. This space is short-lived. The encoder processes
columns sequentially. Accept the measured trade-off for this workload
because the peak working set and median time both fell. The conclusion
does not extend to irregular high-entropy market observations. Remeasure
with the M10.5 population workload. Very small row groups increase both
allocation churn and inventory size. Prefer the standard batch limit.

These are throughput and high-water measurements on one machine.
Three repetitions cannot establish tail percentiles. Failure injection
and the expired-authority check are correctness probes and are excluded
from the successful timing samples. No claim is made about failure-path
latency, other platforms or power-loss durability.
