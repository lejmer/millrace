# Settlement archives

[M10.5c evidence](../benchmarks/trade-archive.md) · [Fund walkthrough](../../examples/README.md#archive-settled-trades) · [History selection](hardening.md)

## Choose what must remain live

Ordinary runs keep every trade in memory. An untraced run can instead
put settled rows in an external directory. Set `scenario.retention` to
`{"Required":{"archive":[],"trace":false}}` and pass `--trade-archive DIR`.
The empty list concerns inboxes. It has no effect on trade storage.
Keep any routes whose full message history the study needs. Requesting
both full trace and external trade storage fails explicitly.

A fill transfers title and establishes the buyer payable, seller
receivable, fee and collateral. [Markets](../../crates/millrace-markets/src/state.rs)
assigns the next run-local ID once. Clearing queues hold those IDs
in venue order. Under external retention a sorted map owns the live
trades. A shortfall leaves every affected leg and hold intact. Only
successful settlement retires the corresponding queue prefix and map
entries. The next ID is independent of resident count. A delayed notice
keeps its original ID, even if delivered after retirement.

No handler reads the external archive. Model-driven history, live book,
latest joint solutions, pending deliveries, clocks and driver memory
follow their existing rules. Outstanding work, declared histories,
role edits, custom laws with long memory and peak simultaneous work
can all grow independently. The bound here concerns **completed trades**
at fixed exposure, venues, trace policy and history demand.

## Commit and recovery

The [runtime](../../crates/millrace-runtime/src/dynamics/archive.rs)
holds a single writer lease and one append stream per venue. Each
`venue-N.mrt` starts with a 32-byte identity derived from the compiled
plan, realisation and venue. FIFO clearing makes each stream sorted by
fill ID. Different venues can settle out of order. Each fixed-width
row stores the preceding digest, the original ID, the complete settled
trade and a SHA-256 digest of the preceding link and payload.

1. Finish validation, ledger staging, postconditions, clock refresh and
   host admission. Append the successful settlement rows. No I/O is
   needed for a deferred set.
2. On error reset all touched frontiers and use normal trial rollback.
   No balance, hold, delivery, trade retirement or result row is published.
   A physical suffix beyond a committed frontier is invisible to readers.
3. After successful writes advance all frontiers and commit the batch.
   Before returning a checkpoint, sync each file and verify its header
   and last committed row through the reader path. The CLI writes a
   fresh checkpoint through a synced temporary file and exclusive rename.
4. Resume with the same plan, checkpoint and archive directory. A saved
   cut stores the live trade map, next ID and one count, last ID and
   digest per venue. Validate the checkpoint checksum, revision, active
   obligations, venue identity, pinned tail and total row count. The
   ordinary checkpoint layout stays unchanged. An external image requires
   its archive and cannot be loaded as an ordinary image.
5. On replay reuse any identical complete rows, finish an identical
   partial row and refuse divergent bytes. Never truncate a newer cut.
   Keep the prior checkpoint until its replacement has been published.

Use trusted local files with exclusive writer locking and normal file
sync semantics. A successful step is an economic commit. A restart
guarantee begins at the last successfully published checkpoint. No
per-trade filesystem sync is required. The CLI saves `DIR/start.mrc`
before the first step. Use `--save PATH` for later cuts. If a run fails,
fix the storage problem and repeat the original invocation with
`--resume DIR/start.mrc` or a later good checkpoint and the same
`--trade-archive DIR`. Use a fresh output destination. Keep the pinned
source, imports, job, inputs, compiled revision, numerical target,
adapter implementations and any externally supplied interventions
needed to reproduce the suffix. Store those inputs separately from the
archive. An independent experiment needs a new directory.

## Reading history

Rust callers select `run.archive_trades(path)` on a new untraced run.
Use `Run::restore_archived` or `Run::restore_archived_with_adapters`
for restart. Call `sync_trades()` before publishing results without a
checkpoint. Use the runtime checkpoint API to persist a run, including
the outstanding map and evidence references.

- `market().trade_count()` counts every fill. `resident_count()` reports
  retained rows. The legacy `market().trades` vector is full-mode storage.
- `run.trade(id)` checks the live map, then searches sorted venue
  streams by ID. Lookup checks the accessed row and its checksum.
- `run.trades()?` merges live and settled rows in original ID order.
  Exhaust the iterator and handle all errors for a full integrity scan.
  This checks the entire chain including internal corruption that a
  constant-work tail check at restart cannot detect.
- `run.archived_settlements()?` returns an independent iterator over a
  pinned external cut. A stalled reader holds one buffer and cursor per
  nonempty stream. It sees no future appends and requires no writer pause.

Human reports, JSON and the dataset snapshot share the same history.
The CLI limits the human preview. Full JSON and the trades table must
still read and emit every selected trade. Resume exports preserve the
[existing distinction](datasets.md) between transitions since the
checkpoint and all trades through the final cut. A CSV or Parquet
dataset remains a separate analytical export.
