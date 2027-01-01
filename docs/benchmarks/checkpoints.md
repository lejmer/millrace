# M2.3 checkpoint and replay measurements

This is the first baseline for [checkpoint format v1](../design/restore.md#checkpoint-format-v1).
The fixed calendar and opening data are retained separately. The checkpoint
stores the position in that calendar, the external commands needed to
reconstruct the run and exact numerical evidence. A small file can still
represent substantial work at recovery.

## Method

Run from the [M2.3 revision](../contributing/implementation.md#m23-verification).
For ordinary execution the control was [M2.2.1g](https://github.com/lejmer/millrace/commit/30a63f123ee57c3c485237c2e9e90f36348d1365).

```sh
cargo bench --locked -p millrace --bench storage -- checkpoints
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench storage
```

Windows x86-64 MSVC, Intel Core Ultra 9 275HX, Rust 1.100.1, optimised
builds, one worker. The system allocator was instrumented with a local
copy of the locked stats_alloc 0.1.10. All schedules and inputs are
deterministic. Each new probe uses one warm-up and seven timed samples.
Tables give medians. Ranges give observed minima and maxima. Binding is
a single measurement after model compilation, opening validation and
numerical preparation. It stamps the selected plans and initial data
once for use across runs.

Capture creates a sealed byte buffer. Parse includes copying the input
slice and verifying its envelope. Restore builds private state, replays
the consumed prefix, rebuilds indexes and checks the result. It starts
with prepared plans and parsed bytes. Disk latency, transport and file
sync are excluded. The [example](../../crates/millrace/examples/replay/main.rs)
exercises file save and resume in separate processes.

## Fixed calendar

The [probe](../../crates/millrace/benches/storage/checkpoints.rs) uses
the [storage fixtures](storage.md#workloads) with C claims of one minor
SEK unit each, two accounts and an opening payer balance of C. Except
for Backlog, the cut includes second C − 1. Claim indexing starts at zero.

| Case | Work through the cut and remaining work |
| --- | --- |
| Dormant | No requests. All claims remain open. |
| Gaps | Only the first and last claims have requests at 0 and 2(C − 1). Both notices are due at 2C. |
| Sparse | Pay claim i at 2i. Every hundredth claim starting at zero sends a notice at 2i + 1. |
| Backlog | Cut at 2C − 1 after every payment. Deliver one notice per second starting at 2C. |
| Wide | One batch pays all claims at second zero. No notices follow. |

The parent stays live. Each replica shares the decoded checkpoint and
retains the original run ID. The probe checks pending counts, the next
instant and identical checkpoint bytes before resuming. It consumes all
remaining outcomes and notices, checks their counts and compares final
checkpoint bytes with uninterrupted execution. The initial advance and
continuation allocate nothing.

| Case | C | Replicas | Capture µs | Parse µs | Restore µs | Continue µs | Drop µs | Restore bytes | Calls |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Dormant | 1,000 | 1 | 1.1 | 0.2 | 1.3 | 0.0 | 0.1 | 4,016 | 2 |
| Gaps | 1,000 | 1 | 1.6 | 0.2 | 2.0 | 0.2 | 0.3 | 4,186 | 6 |
| Sparse | 1,000 | 1 | 2.1 | 0.1 | 16.6 | 16.2 | 0.2 | 4,058 | 6 |
| Backlog | 1,000 | 1 | 3.6 | 0.2 | 42.2 | 39.7 | 0.4 | 4,186 | 6 |
| Wide | 1,000 | 1 | 6.6 | 0.2 | 12.6 | 0.1 | 0.3 | 6,064 | 7 |
| Dormant | 100,000 | 1 | 130.7 | 0.2 | 137.1 | 0.1 | 0.2 | 400,016 | 2 |
| Dormant | 100,000 | 8 | 131.1 | 0.3 | 1502.9 | 0.2 | 197.8 | 3,200,128 | 16 |
| Gaps | 100,000 | 1 | 91.4 | 0.2 | 208.2 | 0.2 | 23.6 | 412,762 | 6 |
| Gaps | 100,000 | 8 | 131.1 | 0.3 | 1684.6 | 3.0 | 285.6 | 3,302,096 | 48 |
| Sparse | 100,000 | 1 | 223.0 | 0.2 | 1785.7 | 1694.6 | 31.7 | 400,186 | 6 |
| Sparse | 100,000 | 8 | 233.1 | 0.8 | 14576.2 | 14151.6 | 241.1 | 3,201,488 | 48 |
| Backlog | 100,000 | 1 | 320.1 | 0.8 | 3689.2 | 3431.9 | 50.2 | 412,762 | 6 |
| Backlog | 100,000 | 8 | 310.8 | 0.9 | 31216.9 | 26878.6 | 255.0 | 3,302,096 | 48 |
| Wide | 100,000 | 1 | 583.7 | 0.6 | 1553.7 | 0.3 | 38.8 | 600,064 | 7 |
| Wide | 100,000 | 8 | 573.9 | 0.8 | 11201.4 | 1.2 | 348.1 | 4,800,512 | 56 |
| Dormant | 1,000,000 | 1 | 1180.5 | 0.2 | 1687.3 | 0.1 | 111.2 | 4,000,016 | 2 |
| Gaps | 1,000,000 | 1 | 1171.4 | 0.3 | 1722.9 | 0.8 | 130.1 | 4,127,050 | 6 |
| Sparse | 1,000,000 | 1 | 3905.6 | 1.1 | 19054.3 | 16500.1 | 147.5 | 4,001,338 | 6 |
| Backlog | 1,000,000 | 1 | 6591.8 | 0.8 | 39792.6 | 31801.4 | 198.0 | 4,127,050 | 6 |
| Wide | 1,000,000 | 1 | 13907.5 | 0.9 | 26491.1 | 0.6 | 297.8 | 6,000,064 | 7 |

Capture and parse happen once each. The remaining columns are totals
for the replicas and exclude the parent. Every checkpoint here is 144
bytes because these schedules require no host edits or activations.
Each capture and parse requests 184 bytes in two allocations including
shared ownership. The original, parsed and reference buffers coexist.
The checkpoint process peaked at 693,825,536 working-set bytes including
fixture construction and used 5.63 CPU seconds. Process peaks here and
below were sampled via PeakWorkingSet64 at 10 ms intervals.

At one million pending notices, binding took 39.62 ms without allocation
and advancing the original through the payments took 36.43 ms. Restore
took 34.88–42.50 ms. The candidate pays for ordinary private state,
including successful delivery IDs and the pending bitmap. Eight replicas
at 100,000 claims request eight times the private bytes of one. A pinned
parent adds another private run. Capture scans balances, successful
deliveries and the latest publication even for dormant plans. This scan
is confined to the explicit boundary.

## Numerical journal

The [deadline probe](../../crates/millrace/benches/deadlines/checkpoints.rs)
repeats the [C7 workload](numerical-storage.md) with one check per second.
Amount due is 10,000 + (i mod 2,001) minor SEK units. The payment at
index n / 2 shares the batch with its check. That check sees 6,000,
later checks see 11,000 and the policy receives one notice. Both paths
reuse a worker and verify shortfalls, input evidence, identities and
publication order. The recorded path logs two edits and a dense joint
activation each time. Capture follows the last check. Comparison visits
the whole equal history of the restored and uninterrupted runs.

| Checks | Plain ns/check | Recorded ns/check | File bytes | Capture µs | Parse µs | Restore µs | Compare µs |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 140.00 | 180.00 | 544 | 0.30 | 0.20 | 2.70 | 6.20 |
| 1,000 | 113.30 | 148.90 | 42,760 | 19.70 | 19.70 | 119.00 | 311.20 |
| 100,000 | 106.86 | 152.53 | 4,550,608 | 1,316.10 | 1,377.80 | 11,283.30 | 30,349.70 |

At 100,000 checks the median recording cost was 45.67 ns per check
(+43%). Samples ranged from 103.61 to 125.25 ns plain and 141.66 to
167.38 ns recorded. Binding took 1.77 ms. Recovery took 11.21–13.47 ms.
The deadlines process peaked at 52,715,520 working-set bytes and used
1.55 CPU seconds. The separate failure, abort and retry loop completed
in 24.33 ms without allocation.

| Phase at 100,000 checks | Allocation calls | Bytes requested | Bytes released in phase |
| --- | ---: | ---: | ---: |
| Plain setup | 26 | 1,046 | 368 |
| Recorded setup | 27 | 4,601,046 | 368 |
| Checks after setup, either path | 0 | 0 | 0 |
| Capture | 2 | 4,550,648 | 0 |
| Restore with no append reserve | 30 | 1,262 | 584 |

The probe reserves 46 bytes per check for these particular inputs.
A restored run shares the sealed prefix. Reserve additional space for
future commands. A new capture copies the used history into one contiguous
buffer, so the existing prefix, reserved suffix and new file can coexist.
Canonical variable-length metadata and dense roster ranges reduced the
100,000-check file from 14,100,144 bytes in the fixed-width prototype.
Removing a second payload copy and compacting the records together reduced
capture from 8.41 to 1.32 ms. Output words remain exact.

## Ordinary settlement control

Initial runs showed a longer drain for Backlog and Burst. To investigate,
we ran the same 57 storage cases with CPU affinity mask 4, including
all outcome and inbox reads. The execution order was initial M2.3,
control twice, initial M2.3 again, then three runs of the revised reader.
Each entry below is a separate process median in ms for one million
claims and one live run. Retry stages and reads each batch twice,
abandoning the first attempt.

| Case | M2.2.1g | Initial M2.3 | Final M2.3 |
| --- | --- | --- | --- |
| Backlog | 53.64, 57.36 | 60.69, 62.25 | 56.93, 55.98, 54.73 |
| Burst | 41.99, 44.31 | 44.58, 43.12 | 43.42, 44.29, 41.53 |
| Sparse | 27.50, 27.49 | 27.64, 27.77 | 27.77, 27.64, 28.20 |
| Serial | 49.16, 50.30 | 50.41, 50.41 | 49.98, 50.16, 50.16 |
| Refused | 16.11, 16.08 | 16.65, 16.59 | 16.94, 44.49, 16.69 |
| Thin | 14.47, 15.08 | 14.56, 15.81 | 16.09, 16.75, 15.97 |

Both readers now use the count already established for a route range.
When it equals the span, every slot is issued and iteration skips the
second bitmap lookup. Gaps still use the hierarchical index. This
removed the consistent Backlog gap in these runs. Each setup matched
the control's allocation count and bytes. Draining and retrying had
zero allocator traffic throughout.

The second final Refused sample set varied from 25.21 to 88.93 ms,
including slower setup and teardown. It prompted the third run. The
ordinary path has no recording state and neither Refused nor Thin
delivers notices. Thin still took about 1–2 ms more per million
requests with only one in a hundred accepted. The settlement changes
reuse the same staging reset and committed request slice, with no
extra pass or allocation. The cause of the residual timing difference
is unresolved. Retain the shared implementation and track this case.
These observations give no general speedup guarantee.

## Decision and limits

Keep recording opt-in and reserve the append buffer before execution.
The measured extra work buys reproducible edits and exact output checks.
Exhaustion rejects the affected command before publication. Tests cover
exhaustion, failed joint activation, retry, corruption, priority changes,
different worker widths and isolated branches. The timed probes exercise
successful replay. Failure paths through the decoder were tested for
correctness only.

Restoring costs the consumed work plus private initialisation, state
verification and a fresh numerical worker. Sparse replay also needs space
for the selected rows. Trace comparison reconstructs both sides until
the first difference. For a payment difference it replays the common
prefix again to recover pre-state. Capturing a long numerical run copies
all retained commands. There is no prefix pruning. If recovery time or
repeated captures dominate a workload, measure periodic materialised
base snapshots against this baseline before adding them.
