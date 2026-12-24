# M2.5c input provenance

[Review finding 2](../reviews/m2.md#2-input-provenance) exposed two
ways to change the answer with unchanged model data. The [regression
suite](../../crates/millrace/tests/provenance.rs) exercises both. The
scheduled path reads the fund's committed SEK 60 and the delivered
SEK 100 obligation. Even a bare recorded commit evaluates the SEK 40
gap and posts the simultaneous advance. Supplying SEK 100 as cash
through either edit API fails.

## Method

Compare [M2.5b](https://github.com/lejmer/millrace/commit/95876e2cbdcfb40e991328b23ce8d55649e7dab2)
with the revision introducing this note. Build and run each probe on
its own revision.

```sh
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench funding
cargo bench --locked -p millrace --bench storage
```

Windows x86-64 MSVC, Intel Core Ultra 9 275HX, Rust 1.100.1, release,
one worker. The locked stats_alloc 0.1.10 came from a local source
override. Build with `--no-run` and launch each binary separately with
affinity mask 4. Poll PeakWorkingSet64 every 10 ms including construction.
The calendars are deterministic. No random drivers or file I/O enter
the measured operations. Wall time includes allocator instrumentation.
Background activity and cache state were uncontrolled.

Unless specified, each timing shows the median and range of process medians, seven
samples per process after warm-up. Plan, VM and context construction
ran once per process. Deadlines ran twice in the order old, new, new,
old. Funding ran in the second round. The standalone storage control
also ran in the order old, new, new, old. These are batch throughput measurements.
They do not establish tail latency or parallel scaling.

## Repeated deadlines

The [calendar](../../crates/millrace/benches/deadlines.rs) delivers one
amount per second, pays C7 halfway through and discloses settlement
one second later. The [recording loop](../../crates/millrace/benches/deadlines/checkpoints.rs)
checks both frozen inputs, instance, result, settlement decisions and
notice count. All revisions process the same deadlines. M2.5b copies
and records two host edits per deadline. M2.5c gathers those two
observations during the joint commit and reconstructs them on replay.
Both retain exact output evidence. The separate manually loaded kernel
control still exercises VM failure and abandoned publication. It runs
after the scheduled probe in M2.5c and before recording in M2.5b.

Unless stated otherwise, each process handles 100,000 deadlines with
one VM lane and result capacity one. Rebuild starts from a decoded
checkpoint with zero extra journal capacity. Compare traverses both
complete histories. Each resumed run reproduced the checkpoint bytes
and had no first divergence from its parent.

| Phase | M2.5b | M2.5c |
| --- | ---: | ---: |
| Schedule (ms) | 18.35 (16.81–20.94) | 16.86 (16.49–19.06) |
| Expression (µs) | 12.25 (9.70–14.50) | 14.20 (12.80–16.10) |
| VM preparation (µs) | 11.65 (10.90–12.60) | 14.10 (11.20–15.80) |
| Context (ms) | 2.07 (1.87–2.43) | 2.22 (2.00–2.81) |
| Record 10 (ns/check) | 215.00 (200.00–240.00) | 180.00 (150.00–210.00) |
| Record 1,000 (ns/check) | 215.00 (168.60–284.60) | 141.00 (136.20–149.90) |
| Record 100,000 (ns/check) | 177.05 (162.30–194.58) | 144.74 (127.88–160.30) |
| Capture (ms) | 1.56 (1.43–1.60) | 0.48 (0.43–0.53) |
| Parse (ms) | 1.51 (1.34–1.74) | 0.47 (0.43–0.57) |
| Rebuild (ms) | 14.09 (12.64–15.15) | 11.71 (10.63–14.07) |
| Compare (ms) | 36.77 (32.37–38.69) | 33.83 (30.18–40.70) |

| Deadlines | M2.5b checkpoint bytes | M2.5c checkpoint bytes |
| ---: | ---: | ---: |
| 10 | 544 | 264 |
| 1,000 | 42,760 | 13,016 |
| 100,000 | 4,550,608 | 1,383,632 |

The joint record costs 11 bytes plus the variable-length settlement
sequence in this one-row, one-integer example. The envelope remains
144 bytes. The two removed edit records explain the smaller file.
No input values or check results are dropped from the reconstructed
trace. The plan retains the stable source identities. Each recording
loop asserted zero allocations, reallocations and releases.

At 100,000 deadlines the journal reservation fell from 4,600,000
to 1,400,000 bytes. Both workers retained another 678 requested heap
bytes after 27 allocations and one release. Capture requested the file
length plus 40 bytes in two allocations. Restore requested 1,262 bytes
in 30 allocations and released 584 bytes in five. The numerical plan
retained 560 heap bytes against 432, with two extra allocations for
the check and ordered reads. The optional pointer adds one word to
the plan handle. VM bytecode and scratch stayed at 184 and 56 bytes.
Process peaks were 52,756,480 and 44,130,304 bytes.

## Funding

Milliseconds for the [funding workload](funding.md#work-and-checks)
with 100,000 offers. The deadline check runs once. Serial and wide
cases exercise many other instants or many offers at the same instant.
Restore stops before first approval. Retry abandons each first attempt.

| Phase | M2.5b | M2.5c |
| --- | ---: | ---: |
| Serial init | 0.15 (0.14–0.16) | 0.15 (0.15–0.16) |
| Serial restore | 0.46 (0.41–0.50) | 0.45 (0.42–0.48) |
| Serial suffix | 9.89 (8.80–10.98) | 9.31 (8.53–10.10) |
| Serial retry | 14.96 (13.26–16.66) | 13.91 (12.48–15.33) |
| Wide init | 0.26 (0.26–0.26) | 0.23 (0.23–0.24) |
| Wide restore | 2.98 (2.77–3.18) | 3.04 (2.62–3.45) |
| Wide suffix | 2.07 (1.97–2.17) | 1.89 (1.70–2.09) |
| Wide retry | 2.80 (2.46–3.14) | 2.74 (2.47–3.00) |

The pending cut remained 144 bytes. Both versions allocated 33 times
for serial initialisation and 35 for wide, retaining 813,454 and
4,813,422 heap bytes respectively. Timed drains and retries had zero
allocator traffic. Restored runs agreed on the loan decisions, payment,
notice, shortfall and final checkpoint. Process peaks were 73,052,160
and 73,125,888 bytes.

## Ordinary controls

Ranges of two process medians in ms for one million claims. The
[workloads](throughput.md#ordinary-settlement) use SettlementRun
directly without a selected kernel, journal or trigger search.

| Case | M2.5b | M2.5c | M2.5b retry | M2.5c retry |
| --- | ---: | ---: | ---: | ---: |
| Plain | 25.90–28.44 | 25.44–26.94 | 43.77–58.54 | 45.52–48.15 |
| Refused | 20.29–21.94 | 18.58–19.76 | 32.18–35.60 | 30.73–32.60 |
| Serial | 52.13–57.41 | 59.11–64.74 | 94.73–129.46 | 95.08–99.79 |
| Permuted | 75.23–78.20 | 80.93–82.33 | 150.54–157.17 | 142.31–149.28 |
| Wide | 11.65–12.05 | 9.86–12.37 | 14.48–17.50 | 13.53–18.37 |

All 57 storage configurations matched in worker allocation count,
traffic at setup and live heap. Peak working set was 730,255,360
and 730,415,104 bytes including fixture construction.

## P09 decision

Keep the checked path. It eliminates two editable inputs per deadline
and preserves the evidence through deterministic reconstruction.
Recording at 100,000 checks took about 18% less time per check and
the checkpoint shrank by about 70%. The shared plan costs 128 extra
heap bytes for these two reads. The median context build cost rose
by 0.15 ms. The [cost model](../design/storage.md) charges trigger
validation to context construction and account resolution to lowering.

Reconstruction and comparison still execute every activation. Earlier
trials showed slower rebuilds. The final implementation shares the
settlement staging path for replay, writes through resolved positions
and compares sorted frozen input columns once each. The final ranges
overlap. The slowest comparison median was 40.70 ms against 38.69 ms
for the slowest control. Retain the full replay reference for M2.5f.

Serial and Permuted ordinary drain medians were slower in both final
pairs. The largest paired differences were 7.33 ms over two million
Serial batches and 7.10 ms over a million Permuted requests. That is
3.67 ns per batch and 7.10 ns per request respectively. These are
observed differences, not limits for other runs. Inspection found
no changed work in the ordinary drain loop or settlement staging.
Retry did not show a matching pattern. Both runs include substantial
wall-time variation. Keep these cases under review before extending
scheduling in M2.5d. The evidence supports the memory and provenance
changes without establishing a uniform throughput gain.
