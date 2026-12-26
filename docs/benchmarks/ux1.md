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

## UX1.5 simulation output

Compare `34af4946` with UX1.5 on the same Windows x64 machine and Rust
1.100.1 MSVC. Use `cargo build --locked --release -p millrace-cli`.
Run one process at a time with the default VM. Use the
[fund command](../design/cli.md#simulation-reports) and a delivery sweep.
The baseline is the old default JSON dump. The other modes use
`--format human`, `--format json` and `--format jsonl` respectively.
Redirect stdout to a file and drain stderr. Warm each mode once, then
reverse mode order on alternate rounds across seven timed repetitions.

For the sweep, write `module many;` to `target/ux5-many.mr` and this
manifest to `target/ux5-many.json`. Replace the one event with N events,
numbered 1 through N. Give each event its own number for id, occurrence,
occurred and tick, and set work_limit to 2N. Run
`millrace simulate target/ux5-many.mr --manifest target/ux5-many.json --through N`.
Each tick takes one clock advance and one batch. There are no random
drivers. Retain the full trace in every mode.

```json
{
  "scenario": {
    "revision": 1, "ticks_per_second": 1, "start": 0, "batch_limit": 32, "work_limit": 2,
    "actors": ["Sensor"],
    "routes": [{"name": "Observe", "source": 0, "recipient": 0, "event": "Reading", "fields": []}],
    "events": [{"id": 1, "occurrence": 1, "revision": 0, "route": 0, "occurred": 1, "at": {"tick": 1}}]
  }
}
```

Record end-to-end wall time in milliseconds, median peak working set in
MiB and warm-up stdout bytes. JSON Lines timing fields vary in length.

| Workload | Format | Median ms | Range ms | Peak MiB | Bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| fund | old | 16.21 | 14.41–18.87 | 8.12 | 5903 |
| fund | human | 16.86 | 14.76–18.37 | 8.70 | 2564 |
| fund | json | 16.00 | 15.34–18.62 | 8.21 | 11179 |
| fund | jsonl | 16.68 | 14.60–18.17 | 8.23 | 12871 |
| 1 | old | 16.06 | 13.49–18.12 | 6.97 | 687 |
| 1 | human | 15.80 | 13.90–18.01 | 7.49 | 455 |
| 1 | json | 16.51 | 12.60–21.32 | 7.07 | 1056 |
| 1 | jsonl | 16.67 | 14.20–18.92 | 7.09 | 1455 |
| 1024 | old | 17.38 | 15.80–18.77 | 7.05 | 94091 |
| 1024 | human | 16.57 | 15.21–19.65 | 7.52 | 1240 |
| 1024 | json | 16.91 | 15.16–17.93 | 7.11 | 160802 |
| 1024 | jsonl | 16.98 | 15.47–18.55 | 7.10 | 193938 |
| 32768 | old | 54.26 | 49.48–64.00 | 25.50 | 3151335 |
| 32768 | human | 38.20 | 35.14–46.99 | 22.52 | 1243 |
| 32768 | json | 51.61 | 46.99–79.70 | 22.13 | 5390435 |
| 32768 | jsonl | 57.25 | 52.43–75.94 | 22.14 | 6439380 |

Human preview examines at most 256 records and seeks directly into the
packed log for the suffix. Verbose mode holds at most 16 activity rows at
a time. Machine output serializes borrowed state and each retained record
in order. JSON Lines shares the output buffer across retained records and
flushes live workflow events. Additional delivery identity fields increase
the wire size. Metadata and final state scale with the model and committed
trades. The input byte buffer is released after decoding. The engine
still retains the configured history and queue. Checkpoint construction
also requires an image and a pending-order index.

The comparison checked every retained record, market event, trade, public
order field, solution, balance, state value, resource, posted flag,
process value, manifest, clock, pending count, realisation and numerical
counter against the old executable. JSON Lines and JSON observations and
summaries agreed. Old and new checkpoint bytes were identical at fund
ticks 2, 5 and 7, funding tick 57540 and network tick 57300, all after
batch 0. Resuming each old image with the new executable reproduced the
uninterrupted JSON bytes.

The human preview does less output work at large N. These measurements
include startup, loading, compilation, execution and file I/O. They cannot
separate steady-state kernel cost, allocation calls, terminal refresh
or slow-reader backpressure. Seven samples cannot establish tail latency.
