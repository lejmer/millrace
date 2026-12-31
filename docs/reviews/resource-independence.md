# Resource independence before M11

[Design requirement A16](../design/axioms.md#a16-resource-independence)
applies to program admission, execution and evidence. Adding unrelated private declarations or
reordering acyclic definitions must preserve the result. A deeper graph
can require more storage without changing which rules are checked.

## What failed and how to check it

| Failure | Change | Regression evidence |
| --- | --- | --- |
| A reverse dependency chain failed at a depth where the opposite declaration order worked. | Track active declarations and instantiations and grow recursive stack segments as needed. Source addresses use machine words. Narrow green entries remain the common frozen layout. | Forward and reverse definitions, quantity chains, true cycles, projections, nested child models and widths on either side of the 32-bit boundary. |
| A helper chain could hide an impossible sample from static analysis. | Walk dependencies until resolved, recursive or unsupported. Retain the obligation when proof is unavailable. | A known invalid draw behind 65 helpers reports MR-B007. |
| The procedure VM ran out of default work, frame and slot allowances. | Check caller budgets and representability. Keep opcode operands in the verified execution plan. Address scalar and vector banks directly. | A million loop iterations sum to 499999500000. Explicit exhaustion remains atomic. |
| Calendar deployment imposed unrequested work, simultaneous batch, burst and population ceilings. | Drive execution from the selected calendar and supplied budgets. Use the complete nonnegative Millrace integer timeline. | A chain of 65 relays delivers at one instant and replays from a checkpoint. An event at the last integer tick succeeds and its positive successor fails. |
| Native generation and differentiation were tied to depth, instruction and machine-word cutoffs. | Use the supplied schedule. An activity vector propagates dependencies when a mask cannot represent all inputs. | 130 inputs, a 65,537-node kernel, active branches and independent generated execution checks. |
| Input, audit, checkpoint, attachment and export cutoffs rejected valid data. | Validate actual lengths, widen private framing and keep batch sizes as streaming controls. Account for retained results and attachments when the owner budgets memory. | Truncation checks, large fields, wide tables, Python client acceptance, an export request above one million rows and 620 records in one cursor update. |
| Calibration dispatched to a fixed set of solver sizes. A 17th parameter failed even with sufficient data. | Reuse a dynamically sized triangular factor and per-fit scratch. Cost is quadratic in the parameter count per row and in retained factor size. | A 37-parameter fit with inverse information, 513 candidates and a 400,000-node mesh checked for complete publication. |
| Study steps, candidates, cases and subsets had unrelated defaults. | Use explicit search budgets and charge actual retained evidence. | Explicitly bounded studies retain open findings. Resume and replay exercise the same question. |
| Market clearing used a recursive search with a fixed maximum number of variables. | Use the candidate vector as the search stack. Time still depends on the number of visited prefixes. | 10,000 variables, unique and ambiguous solutions, both lexicographic orders and budgeted fallback. |
| A late one-tick query could fail because the Poisson mean of a surrounding root was too large. | Partition large roots deterministically. Use centered transformed rejection for means beyond the prior sampler domain. | Moment checks over 4,096 addresses and additive subdivisions at early and late ticks. |
| Table sizes were constrained by private ordinals, partition arithmetic or sentinel values. | Use address-sized positions for ledger slots, dictionary mappings, order overlays, network intervals, adjacency and reverse indices. | Checked maximum indices, empty and stale references, membership edits, posting retries, registry rejection and recovery. |
| Source identities, revisions and package lengths narrowed independently of source spans. | Preserve file and revision counters, and extend the package field prefix when needed. | Distinct files sharing their low 32 bits, immutable edits and rejection of truncated or noncanonical fields. |
| Public scenario positions and batch fields still narrowed long before the underlying tables or event counters. | Use address-sized positions end to end. Preserve clock, burst, rank, batch and retry counters. Use checked calendar products. | Compact family offsets beyond 2^32, a delivery at batch 2^32, maximum rank, 100 ps exact step and wide payload round trip. |
| Observation revisions and enum codes could narrow during import, matching or evaluation. | Carry full publication counters and select compact or wide category storage from the declared dictionary. | High revision wins in causal order. A wide dictionary code retains its high bits. |
| The host conflated the size of one response with the number of requested periods. | Page the selected window, preserving research version checks and actor scope. | An actor reads 300 periods over two pages, without private evidence. |
| Sparse hypothesis search rejected more candidates than a machine word could hold. | Use inline or multiword masks over the same partition. Dense analysis still has to materialise every subset. | Dense equivalence through 16 candidates and individual deletion counterexamples for resumed searches through 131 candidates on x64. |

## Explicit budgets

The optional host budget previously charged a fixed 16 MiB per study and
2 MiB per executor even for tiny inputs. Use the selected model, worker
handles, live states, attachments and response dimensions instead. The
[host rules](../design/host.md#recovery-and-capacity) still estimate
memory from source and encoded sizes. They cannot guarantee an RSS ceiling.
Tests cover a small host with several runs, a study that fits until more
rows or outputs are requested, comparison with both reports resident,
and recovery after a refused batch.

## Boundaries that still matter

An explicit budget is part of the caller's question. A finite optimizer
budget, insufficient evidence or interrupted search must retain its
actual outcome. Callers handling untrusted work should set budgets or
use process isolation. Removing a work ceiling does not prove termination.

Rebuild Rust clients, bundled standard libraries and editor binaries with
the updated compiler. Rust slot, source, clock, payload and search APIs
changed. The source package keeps its compact short-field encoding.
Rebuild empirical captures, private archives and checkpoints from source
inputs before replay. Ordinals, revisions, batch and rank encodings feed
digests. Old and new results can disagree in identity even for identical
economic data. Very small Poisson means no longer produce negative counts.

An integer tick is a nonnegative signed 64-bit Millrace integer. A
delivery identifier has a separate origin encoding. Its namespace bits
do not limit time. Exact counters represented in binary64 must retain
unit precision. A dated calendar supplies only the dates it defines.
A cache, scheduling quantum or trace page may bound work per operation
provided all work remains accessible and the projection is unchanged.

Positions in resident tables are address-sized. Counts, times, revisions
and event identifiers retain their declared numeric domains. External
formats and editor protocols have independent field widths. A physical
boundary must never alias a second identity or silently discard data.
An explicit dense request for all subsets requires space for 2^K rows.
A request for just minimal supports can avoid that allocation.

The tests exercise the wide block path through synthetic widths. They
do not allocate a multi-gigabyte source, billions of actors or a
machine-sized ledger. They do not establish recoverable allocation
failure throughout Rust or qualify every native toolchain. The separate
[M10.9 release decision](m109.md#architecture-review-and-release-decision)
still applies.

## Cost and reproducibility

Use a locked release build and the same inputs on both revisions.

```powershell
cargo build --locked --release -p millrace-cli
cargo bench --locked -p millrace --bench settlement --bench supports
cargo check --locked --workspace --all-targets
cargo test --locked --workspace --no-fail-fast
python -B clients/python/acceptance.py target/release/millrace.exe
```

### Settlement scaling

On Windows x64, Intel Core Ultra 9 275HX, Rust 1.100.1, the release
settlement benchmark measured 1,024 payments on one worker, varying
only unrelated accounts. One initial sweep precedes seven measured
sweeps per retry mode. These are medians. The same outcomes and final
balances are asserted after ordinary payment and after a failed attempt.
The run allocated five times at setup and made no allocations during
the measured postings. Opening balances use another eight bytes per
account. Plan bytes exclude the original model and the opening binding.

| Accounts | Plan bytes | Run setup bytes | ns per payment | ns with retry |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 204,416 | 16,226 | 18.46 | 34.47 |
| 10,000 | 348,416 | 88,226 | 19.24 | 35.25 |
| 100,000 | 1,788,416 | 808,226 | 18.55 | 31.54 |
| 1,000,000 | 16,188,416 | 8,008,226 | 23.54 | 39.45 |

The new private settlement slot uses eight bytes instead of four on
this target, including optional references. Indexing and storage stay
linear. Numerical register indices, network adjacency and order-overlay
positions also grow by a word-width difference. Frozen syntax entries
remain compact when the block fits. Temporary builders and source
spans are wider. File and revision counters add eight bytes per span
on x64. A delivery header grows by eight bytes for optional precedence.
A scalar remains inline and the payload stays within 32 bytes. A priced
message whose identities do not fit the compact representation uses the
general field sequence. Procedure opcodes occupy one byte and reuse operands
in the borrowed plan. These effects vary by workload. There is no
paired baseline for the settlement allocation measurements, the native
generator or the cost of very large data imports.

### Minimal supports

The release benchmark repeats the same decision with additional distinct
premises expressing the same condition. It checks the expected number
of minimal supports, 2(K − 3). The table shows median elapsed time over
1,000 repetitions after an initial call. Each timed call includes
derivation, partitioning and a complete search. Retained bytes describe
the first search object before drop. Emitted supports are counted.

| Candidates | Supports | Branches | Median µs | Retained bytes |
| ---: | ---: | ---: | ---: | ---: |
| 16 | 26 | 111 | 19.8 | 7,456 |
| 65 | 124 | 503 | 112.6 | 20,720 |
| 131 | 256 | 1,031 | 220.3 | 37,336 |
| 256 | 506 | 2,031 | 468.8 | 62,144 |

Branch count depends on the witnesses. Worst-case search time is
exponential. The 256-candidate probe made 4,111 allocations and 26
reallocations including mask copies, compared with 20 and 14 in the
16-candidate run. These figures do not predict the cost of unrelated
models. A reusable pool of wide mask words could reduce these copies.

### Release CLI comparison

Use the original main `40f5439` and the implementation through `e351a40`.
Time `millrace run probe.mr Test x=2` end to end, including process startup,
compilation and rendering. For N definitions, bind `y0000` to `x`, bind
each subsequent name to its predecessor plus one and return the final
name. For the loop use `x=999999` and sum `0..x` in an integer function.
All four inputs run on both revisions.

Warm each executable once per case. Run 11 measured pairs, alternating
which executable runs first. Report median milliseconds with minimum and
maximum in parentheses and median peak process working set in MiB from
Windows `GetProcessMemoryInfo`. Compare the report bytes for each pair.

| Case | Original ms | Updated ms | Original MiB | Updated MiB |
| --- | ---: | ---: | ---: | ---: |
| 64 definitions | 18.32 (17.23–20.18) | 19.55 (17.54–20.46) | 10.11 | 10.50 |
| 1,024 definitions | 21.25 (20.24–25.86) | 22.61 (21.96–23.67) | 11.47 | 11.96 |
| 8,192 definitions | 54.68 (47.35–64.15) | 64.40 (59.45–76.28) | 22.01 | 25.05 |
| 999,999 loop iterations | 59.60 (56.36–65.32) | 63.10 (59.51–66.04) | 10.04 | 10.56 |

Standard output matched throughout. The largest definition chain cost
about 18% more elapsed time and 3.04 MiB more peak working set. The ranges
overlap and process timings include startup. These runs cannot attribute
the difference to one pass. Profile the source span and temporary builder
layouts before choosing a more compact representation. Preserve the wide
fallback in any optimisation.

The final locked all-targets check, release build and Python acceptance
passed. The workspace reported 975 passed and 11 ignored. Separate release
probes evaluated 4,096 nested parentheses, 4,096 reverse dependencies,
4,096 additions and 4,096 chained calls. A 96-level model and 512 nested
quantity declarations resolved. The million-iteration, invalid draw and
relay checks above also passed.

## Merged changes

- [#235](https://github.com/lejmer/millrace/pull/235) Resolve deep syntax, quantities and model dependencies by structure.
- [#236](https://github.com/lejmer/millrace/pull/236) Follow acyclic sampling and information dependencies to completion.
- [#237](https://github.com/lejmer/millrace/pull/237) Remove implicit execution quotas from VM preparation and evaluation.
- [#238](https://github.com/lejmer/millrace/pull/238) Run source deployments without implicit event, population or checkpoint quotas.
- [#239](https://github.com/lejmer/millrace/pull/239) Scale numerical kernels beyond word-sized input sets and narrow schedules.
- [#240](https://github.com/lejmer/millrace/pull/240) Size empirical reads and replay bundles from the supplied data.
- [#241](https://github.com/lejmer/millrace/pull/241) Admit host requests and editor messages by actual size and explicit budgets.
- [#242](https://github.com/lejmer/millrace/pull/242) Use a dimensioned streaming QR solver for authored calibrations.
- [#243](https://github.com/lejmer/millrace/pull/243) Size numerical work from the requested problem and input buffers.
- [#244](https://github.com/lejmer/millrace/pull/244) Use the assignment prefix as an iterative market clearing stack.
- [#245](https://github.com/lejmer/millrace/pull/245) Allow long series labels and any positive output batch size.
- [#246](https://github.com/lejmer/millrace/pull/246) Make study budgets opt-in across the CLI, host and Python clients.
- [#247](https://github.com/lejmer/millrace/pull/247) Require the large mesh to publish all requested values.
- [#248](https://github.com/lejmer/millrace/pull/248) Use the full nonnegative Millrace int domain for tick coordinates.
- [#249](https://github.com/lejmer/millrace/pull/249) Support large Poisson means and exact addressed count increments.
- [#250](https://github.com/lejmer/millrace/pull/250) Allow address-sized source files and syntax blocks.
- [#251](https://github.com/lejmer/millrace/pull/251) Separate change cursor lag from history page size.
- [#252](https://github.com/lejmer/millrace/pull/252) Use the checked procedure operands without narrowing them into bytecode.
- [#253](https://github.com/lejmer/millrace/pull/253) Size ledger references and posting indices from the address space.
- [#254](https://github.com/lejmer/millrace/pull/254) Address scalar and vector VM banks without 32-bit slot ceilings.
- [#255](https://github.com/lejmer/millrace/pull/255) Remove the u32 registry size cap and preserve full mapping positions.
- [#256](https://github.com/lejmer/millrace/pull/256) Size hierarchy and adjacency indices from network storage.
- [#257](https://github.com/lejmer/millrace/pull/257) Remove the half-range venue ceiling from order overlays.
- [#258](https://github.com/lejmer/millrace/pull/258) Keep same-tick batches and burst budgets in the event counter domain.
- [#259](https://github.com/lejmer/millrace/pull/259) Address simulation identities by their actual tables across both IRs and runtime.
- [#260](https://github.com/lejmer/millrace/pull/260) Carry source file and revision identities and package lengths beyond 32 bits.
- [#261](https://github.com/lejmer/millrace/pull/261) Remove the 32-bit frequency cutoff from exact grids, clocks and deployments.
- [#262](https://github.com/lejmer/millrace/pull/262) Preserve wide publication revisions and categorical identities through the VM.
- [#263](https://github.com/lejmer/millrace/pull/263) Separate requested period windows from host response page size.
- [#264](https://github.com/lejmer/millrace/pull/264) Match schedule ranks, settlement priority and partition attempts to full event counters.
- [#265](https://github.com/lejmer/millrace/pull/265) Search minimal supports beyond the machine-word candidate boundary.
- [#266](https://github.com/lejmer/millrace/pull/266) Remove flat machine-sized allowances from host budget admission.
