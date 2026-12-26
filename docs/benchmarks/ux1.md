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
