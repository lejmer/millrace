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

## Token kinds

Same release probe and machine, 21 samples per stage, 10000 declarations.
The first stage classifies keywords and punctuation once in the lexer.
The second also carries a single leading trivia kind in each lookahead slot.
The parser only compares `TokenKind`. Green entries still occupy 20 bytes.

| Stage | Cold min / median / p95 (µs) | Median drop (µs) | Edit median (µs) | Broken median (µs) | Bytes scanned |
| --- | --- | ---: | ---: | ---: | ---: |
| Initial | 4517.7 / 4727.7 / 5310.7 | 447.3 | 125.5 | 5799 | 328925 |
| Enum | 3959.4 / 4121.4 / 4606.4 | 553.6 | 114.1 | 5273.9 | 328925 |
| Enum and leading trivia | 3661.1 / 3931.7 / 4186.1 | 569.2 | 117.7 | 4928.1 | 258918 |

The final cold sample still allocates 5303424 bytes across 10006 allocations
and retains 5040640. Single-edit rescans fall from 23 to 18 bytes. Mixed
runs can still be replayed. The small cold case measured 38.4 µs compared
with 36.8 initially. These sequential samples include machine noise and
allocator instrumentation. They do not establish a uniform speedup.
The first build exposed a naming collision between the scheduling keyword
and contraction symbol. `AtKeyword` and `At` have distinct identities.
The lexer tests every terminal, and the parser tests contextual identifiers,
retained token kinds, recovery, losslessness and cold/incremental parity.

## Linear algebra

Run `cargo run --release -p millrace-numerics --example linear` on x86-64
Windows with the repository toolchain. The probe constructs a binary64
lower bidiagonal matrix with diagonal 2 and subdiagonal 1, and a column
of successive integers starting at 1. It checks cold and reused results
and exact residuals for equality. Counts include allocator instrumentation.
Times are per operation, averaged over 3 cold and 10 reused solves.
The first implementation used Greville updates for this full-rank case.
The second uses exact partial-pivot LU with a triangular norm bound
for the cutoff. Rank-deficient and rectangular systems still use
minimum-norm updates, with a separate orthogonal-column path.

| Order | Cold before / after (µs) | Reused before / after (µs) | Cold allocations before / after | Cold allocated bytes before / after |
| ---: | ---: | ---: | ---: | ---: |
| 4 | 70.7 / 25.2 | 14.6 / 8.1 | 22 / 22 | 4720 / 4488 |
| 16 | 3042 / 174 | 190 / 35.7 | 242 / 242 | 70384 / 69384 |
| 64 | 518728 / 1982 | 3501 / 254 | 4212612 / 4844 | 86100080 / 1126888 |

At 64, retained factor reuse allocated 14712 bytes per solve. Typed buffers
now share the original vector. Construction allocated 32808 bytes instead
of 65552. All 10000 transposes at each size allocated zero bytes.
Contraction with the column took 0.66, 6.99 and 118 µs at increasing sizes.
Dense coefficients, wide exact intermediates, peak RSS and parallel
throughput require separate measurements. The zero pattern favours LU.
The samples give no performance guarantee for general dense solves.

## Static studies

Same toolchain and 21-sample probe as above. Each call starts from a bound
study, recompiles the selection and runs the same study in process. Worker
scratch now lives across trials of the same prepared activation and the
small column lists stay inline. Timings are µs.

| Study | Median before / after | p95 after | Allocations before / after | Allocated bytes after | Live bytes after |
| --- | ---: | ---: | ---: | ---: | ---: |
| FirstBuyLot | 36 / 35.9 | 52.2 | 365 / 357 | 86264 | 1056 |
| SufficientConditions | 129.3 / 86.8 | 91.6 | 1690 / 558 | 155824 | 24224 |
| LotSizeEffect | 53.5 / 53.6 | 63.8 | 616 / 534 | 127086 | 2184 |
| LargerLotsReduceDemand | 76.4 / 72.2 | 75.8 | 977 / 764 | 166880 | 1888 |

The CLI tests change wealth, add a third lot size, limit proof work,
replay a false expectation and distinguish no eligible case from no
support. A single paired trial showed no material time change. This
probe excludes startup, binding, output formatting and editor latency.

### Arm and phase isolation

The first fix for a dormant treatment fault compiled the same selection
twice for both arms. The review version interns the sorted root set and
reuses workers within a run. It shares only the unchanged proof background.
Static model requirements get separate specialisations. No trial value
is reused between arms. Same release probe, 21 samples on the same host.

| Study | Median µs before / isolated / shared | Shared p95 µs | Allocations before / isolated / shared | Shared allocated / retained bytes |
| --- | ---: | ---: | ---: | ---: |
| FirstBuyLot | 35.9 / 37.6 / 41.4 | 57.2 | 357 / 357 / 357 | 86264 / 1056 |
| SufficientConditions | 86.8 / 92.6 / 92.6 | 115 | 558 / 561 / 564 | 158056 / 24224 |
| LotSizeEffect | 53.6 / 95.1 / 58.0 | 67.4 | 534 / 1045 / 543 | 129094 / 2184 |
| LargerLotsReduceDemand | 72.2 / 100.7 / 40.1 | 42.9 | 764 / 1141 / 402 | 87936 / 1888 |

The old filter evaluated an extra treatment, so only compare the last
two versions for equivalent demand. The small fixed cost on support
search buys phase isolation. The purely symbolic path is unchanged.
The paired fault and guard tests in `millrace-cli/tests/studies.rs`
exercise exclusion, admission, independent arm reads and failed checks.

## Shared model definitions

The first runtime model-call implementation after PR #15 used tree maps
for per-activation caching. The revised worker indexes packed values by
routine ID and resets only touched slots. Capacity is retained between
calls on the same thread. Prepared programs share verified code alone.
The same probe, toolchain and machine as above use one warm-up and 21
repeated activations. Two results read the same procedural sum over
`0..n`. Check each against the arithmetic series and its successor.

| n | Median before / after (µs) | p95 before / after (µs) | Allocations before / after | Bytes before / after |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 0.8 / 0.5 | 1.1 / 0.6 | 5 / 2 | 1600 / 496 |
| 10 | 1.1 / 0.9 | 1.2 / 0.9 | 5 / 2 | 1600 / 496 |
| 1000 | 36.5 / 36.6 | 38.0 / 36.7 | 5 / 2 | 1600 / 496 |

Returned maps retain 368 bytes. A worker stores one machine word per
routine and values for demanded definitions, plus frames and registers.
Iteration work grows linearly here. The larger loop shows no material
time improvement. No process startup, decoding, worker creation or
formatting is included. The CLI controls in `tests/models.rs` also
require exactly one solve certificate for two uses, and test fixed,
dynamic, guarded and dormant calls.
