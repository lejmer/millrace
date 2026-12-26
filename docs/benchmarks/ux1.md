# UX1.3 study output costs

## Workload

Compare M10 (`19bf1842`) with UX1.3 on Windows x64, Intel family 6
model 198, 24 logical CPUs, Rust 1.100.1 MSVC. Build each revision with
`cargo build --locked --release -p millrace-cli`. Use one process at a
time, the default bytecode VM and the sequential study driver. There is
no stochastic input, horizon, host or terminal animation in this probe.

Write the following as `target/many.mr`, substituting each upper bound for
32768. Run `target/release/millrace study target/many.mr Run` with each
option below. M10 uses its default full text output.

```text
module many; model M {in x: int; out y: int=x;} expt Run { model m: M; domain m.x in 1..=32768; record m.y; }
```

Redirect stdout to a local file opened before timing and capture stderr.
Rotate the starting mode each round. Warm up once per size and mode,
then measure seven fresh invocations each. Time process creation through
completion with Python's perf counter. Read PeakWorkingSetSize from
GetProcessMemoryInfo on the process handle. The table gives median elapsed
time, observed range, median peak resident memory and warm-up file size.
JSON Lines timing fields can vary in length.

| Cases | Mode | Median ms | Range ms | Peak MiB | Bytes |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | M10 | 15.98 | 13.64–17.25 | 7.06 | 8 |
| 1 | human | 15.73 | 14.93–16.42 | 7.58 | 178 |
| 1 | `-v` | 15.89 | 14.90–19.93 | 7.59 | 178 |
| 1 | `--format json` | 16.40 | 14.94–17.49 | 7.39 | 846 |
| 1 | `--format jsonl` | 15.35 | 14.63–17.13 | 7.38 | 1201 |
| 1024 | M10 | 20.12 | 18.87–21.88 | 7.57 | 26372 |
| 1024 | human | 15.98 | 14.58–18.08 | 7.95 | 744 |
| 1024 | `-v` | 16.53 | 15.66–19.18 | 7.96 | 42849 |
| 1024 | `--format json` | 16.14 | 15.20–17.50 | 7.86 | 116205 |
| 1024 | `--format jsonl` | 18.79 | 16.59–21.68 | 7.85 | 149297 |
| 32768 | M10 | 151.63 | 142.24–165.37 | 35.28 | 1015254 |
| 32768 | human | 37.89 | 35.12–40.60 | 35.68 | 745 |
| 32768 | `-v` | 54.26 | 52.66–59.49 | 35.70 | 1539637 |
| 32768 | `--format json` | 45.10 | 44.29–47.05 | 35.07 | 3866817 |
| 32768 | `--format jsonl` | 102.19 | 95.79–105.52 | 35.57 | 4915718 |

## Interpretation

All modes evaluate the same domain. The default preview limits the text
to 16 cases. Compare full human output using `-v`. The initial verbose
design repeated a table header per case, reaching 3,549,580 bytes and
198.33 ms median at 32768. Compact lines for unpaired sweeps avoid that
repetition. Machine output carries names, inputs and outputs. The JSON
Lines renderer flushes every event to support live readers. Prefer the
buffered document for batch transfer when incremental delivery is unnecessary.

The driver borrows the engine report. Retained finite cases still cost
space proportional to cases and selected bindings. Metadata construction
uses temporary memory proportional to the declaration and its producers.
The machine renderer serialises borrowed case maps. Text allocates formatted
values per visible case. Support search keeps its compact table and frontier
and formats one proof with its witnesses at a time. JSON with a checkpoint
adds temporary disk space proportional to the document. Slow consumers can
block the writer. There is no unbounded output queue.

All invocations succeeded. During warm-up, check the M10 record count
and both machine formats against the complete ordered sequence 1 through
the requested bound. The [process tests](../../crates/millrace-cli/tests/presentation.rs)
also cover a rejected checkpoint overwrite, resumed proofs, open thresholds,
errors and equivalent structured evidence across formats. Host replay and
the existing release probes are separate checks.

These are end-to-end command times. The one-case row indicates fixed
costs including startup and compilation. This probe cannot isolate
compiler, VM and rendering time or count allocator calls and bytes.
Seven repetitions expose variation without estimating tail percentiles.
No claim about engine throughput, terminal repaint cost, slow pipes or
other platforms follows from these numbers.

## UX1.4 compiler commands

Compare `afe63a3d` with UX1.4 on the Windows machine and release
toolchain above. Use the [four example commands](../design/cli.md#compiler-commands)
with stdout directed to a file and stderr drained concurrently. For each
workload start one CLI process at a time, warm each version once, then
alternate order over seven measured repetitions. Use the default VM with
no simulation, stochastic history, checkpoint or concurrent client.
Times include process startup, compilation, execution, formatting and
writes. Report median milliseconds (range), median peak process working
set from GetProcessMemoryInfo in MiB and stdout bytes.

| Command | Before ms | UX1.4 ms | MiB before / after | Bytes before / after |
| --- | --- | --- | --- | --- |
| check | 21.04 (19.17–22.64) | 19.38 (17.17–26.49) | 7.99 / 8.25 | 65 / 296 |
| run | 17.31 (16.31–21.47) | 17.73 (15.70–25.81) | 7.23 / 7.84 | 48 / 427 |
| eval | 18.56 (15.96–20.33) | 17.76 (17.04–22.30) | 7.34 / 7.66 | 80 / 399 |
| inspect | 18.51 (16.63–22.57) | 18.73 (16.47–19.91) | 6.86 / 7.56 | 2388 / 499 |

The default reports use 0.26–0.70 MiB more peak working set in these
examples. Time ranges overlap. The new interface summary moves the
graph listing to `inspect -v`. The fund fixture checks the same three
outputs in storage units. The solve retains both exact coefficients
and its squared residual. Warnings remain on stderr.

For a size sweep write the following to `target/ux4-many.mr`.

```text
module many; model M {in x:vector<int,?>; out y:vector<int,?> = x;}
```

Run `millrace run target/ux4-many.mr M x=ARRAY` with a compact JSON array
of integers from zero through N−1. Include UX1.4 `--format=json` as a
third mode in the alternating sequence. Verify all N entries of the
old output and both structured fields, plus the preview boundary.

| N | Before ms | UX1.4 ms | UX1.4 JSON ms | MiB before / after / JSON | Bytes before / after / JSON |
| --- | --- | --- | --- | --- | --- |
| 1 | 16.88 (16.54–22.91) | 17.62 (16.80–20.78) | 17.35 (15.53–20.40) | 6.90 / 7.50 / 7.25 | 8 / 83 / 820 |
| 1024 | 16.43 (15.66–18.07) | 18.73 (16.57–20.45) | 16.07 (15.40–20.18) | 6.90 / 7.53 / 7.29 | 5039 / 211 / 25210 |
| 4096 | 20.34 (19.20–24.10) | 20.27 (18.72–24.91) | 21.85 (19.10–25.86) | 6.98 / 7.60 / 7.35 | 23471 / 211 / 105082 |

Input decoding and VM storage still scale with N. The report borrows
values, indexes port declarations once and keeps layout metadata per
field. Human previews read a bounded prefix. JSON and verbose array
rendering visit all elements without building a second array. JSON
includes both the bound input and output. Plan details visit each
step only on demand. The renderer retains no state across invocations.
The measurements do not isolate compilation, VM or formatting costs,
allocator counts, tail latency, interactive rendering or slow readers.
