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
| 4 | 16,783,251 | 14 ms | 14 ms | 6,950,912 | 230,888 | 30.4 ms |
| 256 | 1,074,129,682 | 953 ms | 916 ms | 8,265,728 | 230,888 | 36.4 ms |
| 2,560 | 10,741,305,875 | 11.03 s | 8.69 s | 17,469,440 | 230,888 | 35.3 ms |

With 335,544,320 rows on disk, the same capture served 1,000, 10,000
and 100,000 pairs in 0.391, 3.36 and 35.3 ms. No heap allocations
occurred between starting advancement and finishing the reductions.
The copied solver state was 464 bytes throughout. The 100,000-pair
mean alternative minus baseline was 1.7602770555184402 on two runs.
Changing the history length changes the generated final spot.

These controls cover selective reads and terminal pricing. They give no
throughput guarantee for cold storage, unselective fitting, path-dependent
contracts or arbitrary Parquet files. The full digest still costs linear
I/O. The block index grows by 32 bytes per 256 KiB and Parquet footer
storage grows with columns and row groups. Very fragmented files can
therefore cost substantially more than this tape. Use smaller row groups
if a projected column chunk exceeds the admission bound.
