# M3.3 controlled decision pairs

Run `cargo bench --locked -p millrace --bench experiments --no-run` with
the [M3.2b protocol](requirements.md#method). The [probe](../../crates/millrace/benches/experiments.rs)
uses the same 13 rows, changes one share to two at 0.4%, and selects
adjustment or lots. One prepared VM with width one, two live workers
on one thread, one proof. Every trial replays two decisions and checks
the first difference. The original pair timings exclude history, draws
and JSON. Two processes, one first call then 1,000 timed repetitions,
4.60–5.15 MB process peak. The [exit controls](m3-review.md) add a
venue intervention and an open obligation export.

| Work | Warning median µs | Lots median µs | Combined p99 range µs | Requested B |
| --- | ---: | ---: | ---: | ---: |
| Validate | 0.1–0.2 | 0.1 | 0.2 | 10 or 17 |
| Construct pair | 9.7–9.9 | 8.8–8.9 | 11.2–20.6 | 17,158 or 17,165 |
| One pair | 5.7 | 5.4–5.5 | 6.0–7.3 | 8,176 |
| 16 pairs | 86.6 | 86.7–86.9 | 108.1–119.9 | 130,816 |
| 128 pairs | 695.4–700.4 | 696.6–697.4 | 816.9–1,035.6 | 1,046,528 |

This establishes the first linked-pair baseline. Validation uses one
temporary byte per step through the target and checks frozen references.
Setup includes cloning fixture inputs, revalidating the proof model,
two private populations and two capacity-one result buffers. It used
96 allocations plus four growths and retained 5,532 B. First trial
cost 13.0–58.2 µs. Per trial, 12 allocations cover replay scratch and
owned decision evidence. Dropping each trial releases those 8,176 B.
This is deliberately paid outside kernel activation. Keeping N trials
instead retains N evidence records. Per-row lookup takes logarithmic
time per fixed column and per region lookup. A future sweep that needs
only aggregates should measure a borrowed comparison before retaining
whole histories. The warning changes no numerical work. Replay controls
and the [tests](../../crates/millrace/tests/experiments.rs) check the
same outputs, equal-result cases and background refusal.

## Research export

The same probe now isolates `Trial::record` and JSON encoding after
one pair. Reuse an already sized byte vector and black-box its contents.
Two processes, one first call and 1,000 individual timings per target,
4.69–5.23 MB peak working set. The warning record used 19,685 B at
16.1–16.4 µs median and 21.8–23.1 µs p99. The ordinary pair used
19,646 B at 16.0–16.3 µs median and 20.8–22.1 µs p99. Zero allocator
traffic after sizing on this four-candidate workload. The sink, storage
and reader are separate costs. Export streams the traces, proof steps,
classification and witnesses. Classification alone has one entry per
subset. The background index can spill onto the heap for larger models.
For repeated research results compare referencing one immutable proof
with repeating the full evidence before introducing a shared dictionary.
