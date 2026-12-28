# Sharing an empirical history across pricing paths

Run the [benchmark](../../crates/millrace-host/benches/history.rs) on a
64-bit machine. Its default writes 16 MiB of column values. The large
case requires about 11 GB of temporary storage. The operating system
removes the anonymous file when the reader closes it.

```powershell
$env:MILLRACE_HISTORY_GROUPS = "2560"
cargo bench --locked -p millrace-host --bench history
```

Each row group holds 131,072 uncompressed rows of four INT64 values
with dictionary encoding disabled. Generate an ordered tick tape. Pin
the whole file and project economic time, publication and price over
the last 4,096 ticks. Resolve spot once from the last eligible quote.
Price the same one-year call with diffusion and a scheduled jump using
paired terminal innovations. Compare the bits of the paired mean after
restarting halfway. Each pair uses a new draw address. A path needs the
common spot and terms, and never opens a file.

## Measurements

One optimized Windows run per size with Rust 1.100.1, instrumented
system allocator and a warm filesystem immediately after generation.
Times are wall clock. Peak is the highest process PeakWorkingSet64
observed by the parent at 10 ms intervals, including generation. It
excludes the operating system file cache. Retained bytes are the net
allocator change across capture, including teardown of the index and
decoder. The entire result snapshot remains live through simulation.

| Groups | File bytes | Generation | Capture and projection | Peak bytes | Retained bytes | 100,000 pairs |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 16,783,251 | 13.5 ms | 13.9 ms | 6,950,912 | 230,888 | 30.6 ms |
| 256 | 1,074,129,682 | 849 ms | 715 ms | 8,265,728 | 230,888 | 31.6 ms |
| 2,560 | 10,741,305,875 | 10.74 s | 7.83 s | 17,694,720 | 230,888 | 35.8 ms |

With 335,544,320 rows on disk, the same capture served 1,000, 10,000
and 100,000 pairs in 0.845, 3.57 and 35.8 ms. No heap allocations
occurred between starting advancement and finishing the reductions.
The copied solver state was 480 bytes throughout. The sealed checkpoint for a single
paired run uses 88 bytes on disk. The 100,000-pair
mean alternative minus baseline was 1.7602770555184402 on two runs.
Changing the history length changes the generated final spot.

These controls cover selective reads and terminal pricing. They give no
throughput guarantee for cold storage, unselective fitting, path-dependent
contracts or arbitrary Parquet files. The full digest still costs linear
I/O. The block index grows by 32 bytes per 256 KiB and Parquet footer
storage grows with columns and row groups. Very fragmented files can
therefore cost substantially more than this tape. Use smaller row groups
if a projected column chunk exceeds the admission bound.

## Batched collection membership

Check logical results and the first failing work limit before treating a
batch as complete. Compare with repeated scalar membership over the same
integer keys and input order. Charge one unit per result, one per key
packed and ordinary lookup costs for scalar probes. Keep batches at or
above 64 probes and at least twice as many probes as keys on the packed
path. Limit the temporary table to 262,144 buckets of four full u64 keys
(10 MiB on the measured host). If a bucket overflows, any miss in it
falls back to the original persistent index. The receiver is immutable.

```sh
cargo test --locked --release -p millrace-vm --lib measure_membership -- --ignored --nocapture
rustc --edition 2024 -O --crate-type lib --emit=llvm-ir,asm crates/millrace-vm/src/procedure/collections/packed.rs --out-dir target
```

One x86-64 Windows run, Rust 1.100.1, elapsed nanoseconds per input.
Each measurement includes allocating the Boolean result and, on the
batch path, rebuilding the scratch index. Inputs repeat a mix of present
and absent signed integers, with every 67th distinct ordinal replaced by
a nullable key. The scalar column uses the regular membership operation
without a Millrace function call per item. These are local observations.

| Distinct input ordinals | Probes | Bucket bytes | Scalar ns | Batch ns |
| ---: | ---: | ---: | ---: | ---: |
| 7 | 13 | 0 | 29 | 34 |
| 32 | 64 | 640 | 28 | 16 |
| 32 | 4,095 | 640 | 30 | 13 |
| 1,024 | 2,048 | 20,480 | 77 | 52 |
| 1,024 | 65,537 | 20,480 | 53 | 38 |
| 16,384 | 131,073 | 327,680 | 77 | 47 |

The optimized module used four-lane i32 multiplication for the hash
and two-lane i64 comparisons of the first candidates. Bucket addresses
are gathered individually. The scalar tail and exact overflow checks
use the same key identity. Safe Rust allows targets without those
instructions to use scalar operations. Regression cases cover unaligned
starts, short tails, zero, nullable keys, collisions, removal, and repeated
input in both maps and sets. Memory here excludes the caller's existing
ordered collection and the mandatory output sequence.

## Result buffers and Arrow

Keep the existing typed batches for Parquet export. They provide the
dense values and definition levels required by that writer. A consumer
of [Arrow primitive buffers](https://arrow.apache.org/docs/format/Columnar.html#fixed-size-primitive-layout)
can borrow a contiguous Int64 payload with no missing values for the
duration of a batch. Do not retain such a borrow across `clear`. With
gaps, expand into scratch slots and pack one validity bit per row. Keep
the source batch alive until conversion completes. A retained C stream
needs its own ownership and release policy.

Run both experiments from the repository root with DuckDB 2.0.1 in the
Python environment used by [North](../../examples/north/README.md).

```sh
cargo bench --locked -p millrace-results --bench layout
python examples/python/north/layout.py
```

The [Rust probe](../../crates/millrace-results/benches/layout.rs) checks
every slot of one nullable column, including the final partial byte of
a 4,095-row batch. Below are 65,536-row results from one optimized run,
reusing buffers for 128 passes. Bytes count logical payload including
levels or validity, excluding spare capacity. Build and convert are
separate elapsed times in ns per input row.

| Missing | Typed bytes | Additional bytes | Build | Convert |
| ---: | ---: | ---: | ---: | ---: |
| 0% | 655,360 | 0 | 4.01 | <0.001 |
| 6.25% | 622,592 | 532,480 | 5.74 | 0.79 |
| 50% | 393,216 | 532,480 | 4.39 | 0.72 |
| 100% | 131,072 | 532,480 | 4.94 | 0.71 |

The [Python control](../../examples/python/north/layout.py) performs a
count and sum on 1,048,576 rows with one thread per connection. It checks
both against independent integer formulas. Median ns per row over nine
runs, including creation of the relation and transfer to the second
connection when using the Arrow C stream, were 1.21 / 4.82, 1.90 / 7.77,
2.27 / 7.16 and 1.67 / 6.49 respectively for direct / stream access.

These are two different experiments. The first isolates physical layout
conversion. The second includes execution and interchange in DuckDB.
Neither measures a full Arrow Rust writer. Keep the Arrow implementation
dependency outside the compiler and VM. Reconsider a dedicated adapter
when a consumer can use buffers directly, measuring its own release
policy, string offsets, Boolean packing and end-to-end throughput.

## North end to end

These are historical M10.6 measurements. See the [M10.7 comparison](computation.md#north-from-written-functions)
for the current source-defined pricing path.

Run `cargo bench --locked -p millrace-host --bench north` from the
repository. The bench loads the five written modules that participate
in Valuation. It retains the old revision while applying a trailing
newline to the root file, then fits and prices both independently. It
asserts shared identity on 16 warm queries, checks the number of log
increments and recovers both regime volatilities within 0.001. The
allocator counts include the returned objects. Negative retained
deltas mean a phase released earlier storage.

One optimized Windows run using the allocator above gave the following
results. These timings include clock and instrumentation costs. The
cold query starts with a populated source workspace and no study result.
CSV reads below include file handling, digest, decoding and construction
of the immutable index. This small control does not time the terminal,
report rendering or external export.

| Phase | Wall time | Allocations | Retained delta in bytes |
| --- | ---: | ---: | ---: |
| Load sources and standard workspace | 669 µs | 374 | 67,064 |
| Cold study | 3.74 ms | 8,536 | 1,070,688 |
| Repeat, each | 0.1–0.5 µs | 0 | 0 |
| Update and rebind | 2.10 ms | 7,721 | 449,189 |
| Closes | 566 µs | 45 | 2,408 |
| Select and check | 32 µs | 18 | 1,024 |
| Historical fit | 16 µs | 11 | 1,472 |
| Option chain | 334 µs | 57 | 2,808 |
| Three calibration families | 335 µs | 416 | 6,992 |
| Four comparisons of 8,192 pairs | 10.12 ms | 1 | 1,120 |
| Drop study inputs and results | 6 µs | 0 | −15,824 |
| Release both workspaces and plans | 389 µs | 0 | −1,022,485 |

The six research phases retain 15,824 bytes together, all released by
the first drop. The second execution has the same six allocation counts.
A first use can also initialise process-wide library state. The workspace
release delta alone does not measure a leak. Editing even whitespace
invalidates a root study because source positions are revision-specific.
A warm read of the same revision avoids the bind completely. This is
one fixture, with no assertion on a machine-specific latency threshold.
