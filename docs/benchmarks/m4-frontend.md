# M4 frontend measurements

Windows x86-64, Intel family 6 model 198, Rust 1.100.1, release.
Run `cargo run --release -p millrace-frontend --example probe`.
Each row covers 21 samples in one process with allocator instrumentation.
Durations are µs, measured with the input already resident. Live bytes are
the net allocator delta before dropping the result, excluding shared input.
Drop is median teardown time. These numbers measure frontend work only.

| Case | Min | Median | p95 | Drop | Allocations | Bytes allocated | Live bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 cold | 35.2 | 36.8 | 56.1 | 3.0 | 106 | 53728 | 51040 |
| 100 edit | 1.9 | 2.0 | 3.1 | 0.5 | 4 | 5136 | 2848 |
| 10000 cold | 4517.7 | 4727.7 | 5310.7 | 447.3 | 10006 | 5303424 | 5040640 |
| 10000 edit | 117.5 | 125.5 | 137.7 | 43.2 | 4 | 401136 | 240448 |
| 10000 malformed | 5352.2 | 5799 | 6118.5 | 1143.6 | 30008 | 7552016 | 6240656 |
| 55 nested groups | 7.2 | 7.5 | 11.5 | 0.2 | 6 | 25568 | 5024 |
| 10000 source and first index | 179.4 | 195.7 | 221.4 | 0.3 | 4 | 324608 | 324608 |
| 10000 paged edit | 2 | 2.1 | 2.4 | 1.8 | 51 | 4784 | 4784 |
| 10000 full ordered map edit | 46.9 | 51 | 92.8 | 28.6 | 1666 | 196112 | 196112 |
| 10000 dense vector edit | 0.5 | 0.6 | 3.4 | 0.1 | 1 | 40000 | 40000 |

All generated constants reference one definition. The 258918-byte input
produces 230025 entries at 20 bytes each. A full scan visits 328925 bytes
including trivia replay. Replacing the first literal scans 23 bytes and
reuses 10002 blocks. Cached position and red lookup allocate nothing
and approach timer resolution. Parsing and teardown are linear in input
and reports apart from diagnostic sorting. The edit still compares bytes
and rebuilds the flat block directory. Source replacement copies text.
Paged maps save storage for sparse IDs while dense IDs favour vectors.

Release workspace tests and the edit oracle compare token text, tree and
diagnostic equality. No economic workload changed. This probe excludes
peak RSS, editor rendering, concurrent scheduling and semantic analysis.

## Exact model queries

The same probe on the fund source and its finance dependency, after
building the index, measures 38.3 / 43.1 / 58.0 µs (min / median / p95)
for binding, 3.9 µs teardown, 316 allocations, 50844 bytes allocated and
22099 retained. A dependency-validated lookup measures 0.3 / 0.4 / 0.6 µs,
four allocations and 255 temporary bytes. Module indexing still rebuilds on
workspace changes. The single-row CLI prepares kernels per invocation.
These costs are outside the existing batch benchmark. First checks exposed
a reserved word in the test model and misidentification of premise categories
as names. Both were corrected before measuring.
