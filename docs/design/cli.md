# Command-line output

UX1.1–UX1.3 establish the conventions with `millrace study FILE NAME`.
UX1.4 applies them to `check`, `run`, `eval` and `inspect`. UX1.5 adds
`simulate`. UX1.6 covers research and comparisons. UX1.7 connects the commands.
UX1.8 [follows a study across Studio and the CLI](host.md#study-editor).

At narrow widths, hints wrap at word boundaries. Simulation and research
headings move the status onto a separate line when necessary. Identifiers
and exact quantities remain intact.

## Help and navigation

Run `millrace --help` for the first check, inspection and model run.
Use `millrace help COMMAND` or `millrace COMMAND --help` for worked examples
and `millrace COMMAND -h` for the shorter option list. The examples assume
the repository root. See the [CLI setup](../../examples/README.md#run-the-examples).
The command grammar and Clap usage errors are in English. `--locale`
selects the language for reports, progress and compiler diagnostic notes.

`check FILE [OTHER_FILES...]` suggests one example per available action
in the first file. Add `-v` to see additional names. Suggestions preserve
the remaining files as `--lib` arguments. The CLI reads cached top-level
syntax for studies, standalone models, constants and zero-argument
routines, skipping generic declarations. This finds candidates without
evaluating them. It cannot guarantee that every candidate will run.
For scenarios, actors, populations, mechanisms and models with dynamic
members, discovery offers `help simulate` for the clock and manifest.
When a path cannot be quoted safely, the CLI offers command help instead.

A mistyped target can show up to five alternatives from that file. Missing
bindings can point to `inspect` for the model's interface. Human navigation
text stays out of JSON reports, JSON Lines events and structured diagnostics.
Use `-q` to hide suggestions in a successful report.

`inspect FILE TARGET` accepts a model, experiment, query or hypothesis.
Only models accept `--out`. An unknown target (`MR-CLI001`) has no source
location because the name came from the command line. An unsupported
declaration (`MR-CLI002`) points to its name in the source. Both errors
suggest inspection targets from the entry file in human output. Using
`--out` on a study (`MR-CLI003`) reports an option error without a source
location. Structured diagnostics use `primary: null` for these command-line
errors without a source location.

### Source and package workflows

```sh
millrace fmt examples/research/credit.mr
millrace emit docs/language/examples/rebalancing.mr LotSizeEffect -o selected.mr
millrace check selected.mr
millrace package examples/research/credit.mr credit.pkg
millrace verify credit.pkg
```

`fmt` prints reindented source and leaves the input alone. `emit` prints
standalone source unless `-o FILE` is set. Both file-producing commands
require a new destination. `package` writes only to the specified file.
After a successful file write, human progress suggests how to check the file.
Progress on these commands goes to stderr, including when forced with
`--progress always`. Use `--diagnostic-format json` for structured stderr.
The private `host` command reserves its pipes for the client protocol.

`verify` checks the package and runs compiler diagnostics on the packaged
modules, including any bundled library modules. It does not authenticate
the publisher. Package paths identify modules inside the archive.
Use `--format json`, `--format jsonl` or `-o DIR` as with `check`.

## Compiler commands

For an explicit `std.numerics` result type, `check` suggests `eval --solve`.
Use `check -v` to see additional candidates in the entry module.

```sh
millrace check docs/language/examples/rebalancing.mr
millrace run docs/language/examples/rebalancing.mr RebalancingFund wealth=10000000 net_flow=0 weight_a=0.4 weight_b=0.3 return_a=0.004 return_b=0 price_b=2500 lot_size=1 venue_open=true
millrace eval docs/language/examples/algebra.mr estimate --evidence
millrace eval examples/numerics/methods.mr fit --solve
millrace inspect docs/language/examples/rebalancing.mr RebalancingFund --out buy_shares
```

| Command | Question | What to look for |
| --- | --- | --- |
| `check` | Which modules passed and what deserves attention? | The fund has four studies. Warning `MR-W001` points to a recorded amount that does not depend on lot size. Add `-v` for file paths. |
| `run` | What does the fund buy? | An adjustment of 48.00 SEK buys one share at 25.00 SEK. Enter monetary arguments in storage units (öre here). Inputs, parameters and observations show supplied or defaulted values. |
| `eval --solve` | Did a candidate separate from the alternatives? | The [numerical example](../../examples/numerics/README.md) compares three candidates on matched draws, checks 1.2 on fresh draws and reports whether both comparisons resolved. |
| `eval` | Can I trust the estimate? | Both coefficients are 7/10. The matrix has rank one and the squared residual is 1/5. Warning `MR-W003` leads to the solve inside `fit`. |
| `inspect` | What would I need to supply, and how is the output computed? | The interface retains declared inputs. `--out` selects `buy_shares` and its obligations. Add `-v` to follow the graph from the inputs to the published result. |

`check` counts declarations by source module, excluding the implicit
standard library. Models include mechanisms, functions include predicates
and studies include experiments, hypotheses and queries. These counts
describe the source. They do not measure executed paths or generic
instantiations. Pass several files positionally to check them together.

The CLI follows module imports in sibling files. For example, `using ledger;`
and `using ledger.Firm;` can resolve through `ledger.mr`. Dotted imports
also probe matching subdirectories. For example, `using markets.activity;`
can load `markets/activity.mr`. When a file declares a matching dotted
module, imports start above those module directories. Explicit `--lib FILE`
arguments remain available for dependencies outside that layout.
`run` shows the bindings available to the model. A binding can be present
even when evaluation skips its branch. `inspect` shows declared types
and defaults without evaluating outputs. In verbose scalar graphs,
`%n` identifies a step and the arrow names its destination. A branch
demands only its selected arm. Procedure plans show compiled routine
sizes, independent of how often the VM might call them.

For a study, `inspect` shows the full observation plan without opening
the data sources. Use `-v` for the declaration sites of datasets, columns,
partitions and lookups. The terminal uses one-based line and column
numbers. Structured output retains the original zero-based ranges.
The plan hint belongs below the table and disappears in verbose mode.

`run` and `eval` show up to 16 array elements in full. Larger arrays
show their shape and a preview. Use `-v` for full values, source detail
and linear solve evidence, or `--evidence` for solve detail alone.
Quiet output keeps results and explicit evidence. Diagnostics stay on
stderr. The JSON formats always include complete values and solve records.

## Saving analytical results

Add `-o DIR` to `check`, `verify`, `run`, `eval`, `inspect`, `study`, `research`,
`compare` or `simulate`. Choose a new directory each time. Relative paths
start in the working directory where you invoked Millrace. After publication,
the human report ends with the full absolute path under **Dataset**, even
with `-q`. A failed check that publishes diagnostics reports the path on
human stderr. JSON and JSON Lines receive no extra text. Parquet is
the default. Use `--output-format csv` for text files. Report options,
diagnostic language and verbosity are independent of
[table selection](datasets.md#analytical-commands). A check that finds
errors still fails and can publish its diagnostic rows.

## Simulation reports

For [periodic requests](series.md) show the number of complete periods,
partial ticks and the latest scalar readings. Export full member rows,
histograms and interval history with `--tables series -o DIR`.

Use [dataset output](datasets.md#writing-a-dataset) for committed tables independently of the report.

Run a [source experiment](../language/deployments.md)
directly. Select a policy explicitly to run just that arm.

```sh
millrace simulate examples/sundvik/experiments.mr
millrace simulate examples/sundvik/experiments.mr --for "5 hours"
millrace simulate examples/sundvik/experiments.mr --for 1mo
millrace simulate examples/sundvik/experiments.mr --experiment PayrollBridge --emit-job target/bridge.json
```

With no name, select the unique local baseline. Multiple baselines require
`--experiment NAME`. A source run defaults to the last tick of its year.
Use `--for` or `--through` to stop earlier, and `--seed` or `--replicate` to vary the
realisation. The optional job stores resolved run inputs. Replay it with
the same sources, `--manifest target/bridge.json` and the inclusive horizon.

### Choose the run length

Use **`--for DURATION`** for a length measured from the original scenario
start. Give a positive number with one unit, such as `5h`, `1.5h` or
`"90 minutes"`. Quote values containing spaces. Use **`--through TICK`**
for an absolute inclusive endpoint. The two options are mutually exclusive.

| Unit | Short form | Meaning |
| --- | --- | --- |
| Nanosecond, microsecond, millisecond | `ns`, `us` or `µs`, `ms` | Exact subdivisions of a second |
| Second, minute, hour | `s`, `m`, `h` | 1, 60 or 3,600 seconds |
| Day, week | `d`, `w` | 24 hours or 7 days |
| Month, year | `mo`, `y` | Whole calendar months or years from January 1 |

Fixed lengths must give a whole number of ticks on the scenario clock.
Millrace includes the first tick and excludes the next interval's first
tick. At 1 Hz with a start of zero, `--for 5h` and `--through 17999`
are identical. Starting at tick 57,300, `--for 421s` ends at tick 57,720.
On resume, repeat the original duration. Time already simulated counts
toward that total. The report shows the planned duration even when paused.

The source calendar covers one year. `--for "1 year"` includes February 29
in leap years, and `--for 1mo` covers January. A resolved JSON job carries
ticks without a calendar origin. Give an explicit length such as `365d`
or `366d` for those jobs. Neither form changes the simulation clock.

An explicit manifest selects an external job. With no source baseline
and no explicit selection the CLI looks for adjacent JSON. Supply the
horizon for these runs. For example, try the fund and funding deadline.

```sh
millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12
millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/funding.json --through 57720 -v
```

The **tick** is the economic clock. A batch groups simultaneous activity
at that tick. A zero-delay consequence can arrive at a later batch of
the same tick. The last batch can precede the final clock. The fund
finishes at tick 12, having processed its last delivery at tick 10.
Sequence numbers in the verbose trace order committed transitions.
Several records can share a sequence. Preserve their order.

| Human identity | Origin | Exact delivery ID |
| --- | --- | --- |
| Input #n | Authored manifest event | n |
| Calendar #n | Expanded calendar entry | 2^62 + n |
| Generated #n | Runtime scheduling, routing or a crossing | 2^63 + n |

The number is an offset in its own range. Use the prefix too.
A trade number indexes the trades of this run and stays the same across
deliveries. A loan or claim number is its manifest key. Account numbers
are positions in the account table.

In the fund example, **Input #6** places the buy order. **Trade #0**
fills at tick 2, batch 0. Fill notices arrive at batch 1. The buyer has
2.00 SEK locked. The seller's first payment fails, then a loan provides
the missing cash. **Generated #2** settles trade #0 at tick 7, batch 0.
The venue receives 0.10 SEK. The seller repays the loan at tick 10.
See the [market guide](markets.md) for the immediate-settlement control.

The activity preview considers the first and last 128 retained records.
It shows up to eight early and eight late effects, skipping delivery and
queue bookkeeping. If there are no such effects it shows the first
deliveries. The other sections show up to 16 entries each. `-v` expands
all pages, including queue links, sequence numbers and numerical evidence.
`-q` suppresses activity and progress. When the manifest disables trace
retention, use the final state and trades. Missing evidence cannot be
reconstructed by increasing verbosity.

With trace disabled, `--trade-archive DIR` moves settled trades to
[external storage](trade-archive.md). Start with a new directory and use
the same one on resume. The CLI writes `DIR/start.mrc` before stepping.
Use `--save` for a later cut. The JSON summary and the exported trades
table retain every trade in the original order. See the [fund example](../../examples/README.md#archive-settled-trades).

### Verify checkpoint replay

From PowerShell in the repository root, pause at tick 5 after batch 0.
The loan is active and the trade is unsettled. Keep the requested horizon
unchanged. Checkpoints require a fresh filename and trusted input.

```powershell
$run = @('simulate', 'docs/language/examples/rebalancing.mr', '--manifest', 'examples/markets/fund.json', '--through', '12')
$checkpoint = Join-Path 'target' ("loan-" + [guid]::NewGuid() + ".mrc")
millrace @run --pause-after 5 0 --save $checkpoint
if ($LASTEXITCODE) { throw 'Pause failed' }
$full = millrace @run --format json
if ($LASTEXITCODE) { throw 'Run failed' }
$resumed = millrace @run --resume $checkpoint --format json
if ($LASTEXITCODE) { throw 'Resume failed' }
$full -ceq $resumed
```

Expect `True`. The process tests also compare the bytes directly.
An arbitrary shorter `--through` can add a numerical integration
boundary, changing work counters and sequence numbers. See the
[dynamic run guide](dynamics.md) for the distinction.

## Try the same question four ways

Use the [fund example](../language/examples/rebalancing.mr) from the
repository root. Each command exercises a
different task. Try to answer the question before expanding the evidence.

| Name | Question | What to look for |
| --- | --- | --- |
| `LotSizeEffect` | What changed when lot size doubled? | The budget remains 48.00 SEK. The executed purchase drops from one share to zero. The warning identifies the unchanged dependency. |
| `LargerLotsReduceDemand` | Why does the hypothesis fail? | At a return of 0.005 both arms buy two shares. The report evaluates the strict comparison and counts excluded cases separately. |
| `FirstBuyLot` | Which threshold matters? | The venue must be open. Use `--explain` to trace the inequality or `--steps 2` to leave the proof open. |
| `SufficientConditions` | Is the list of minimal supports complete? | Use a one-branch slice and a fresh checkpoint, then resume. Inspect witnesses with `--explain`. |

```sh
millrace study docs/language/examples/rebalancing.mr LotSizeEffect
millrace study docs/language/examples/rebalancing.mr LargerLotsReduceDemand --width 42
millrace study docs/language/examples/rebalancing.mr FirstBuyLot --assumptions --explain
millrace study docs/language/examples/rebalancing.mr SufficientConditions --branches 1 --save target/frontier
millrace study docs/language/examples/rebalancing.mr SufficientConditions --resume target/frontier --explain
```

A checkpoint is trusted local state tied to the same sources and study.
Choose a new path for each save. A resumed slice emits only new proofs.
Keep results from preceding slices if the complete set matters.

## Human study reports

The heading identifies the declaration, module, scenario and model.
Put conditions beside the question. Show changes beside both absolute
values. Use the original names so readers can find them in the source.
The footer distinguishes the finding from command completion.

- A dash in the change column means unchanged for a measured pair.
  Positive and negative numbers describe direction. Neither implies value
  to a participant. A missing measurement has no numerical delta.
- Quantities use the declared decimal scale. For example, 4800 storage
  units at scale 2 display as 48.00 SEK. The finance vocabulary shortens
  instrument and lot counts to shares and lots. Keep exact fractions when
  a decimal would require rounding. Steps use labelled storage units.
- Use bold bright blue for headings and column labels, cyan for names
  and magenta for values with their units. Arrows, comparison operators,
  unchanged markers and rules use the terminal's dim neutral colour.
  Apply the same roles to lists, tables, stacked results and explanations.
  Progress retains bold cyan activity, green completion and red failure.
  Keep incomplete findings amber. Always keep a textual distinction.
  `--color auto` is the default. Use `never` for plain output or `always`
  to force colour.
- `--width N` sets the layout budget in terminal columns (minimum 24).
  The default uses terminal detection with a 100-column fallback. Measure
  plain text before adding styling. Align adjacent intervention and
  condition values with two spaces after the widest label. Align numeric
  table entries at the decimal point, including implied points on integers.
  Narrow tables stack labelled values.
- Input and output name columns use up to half the available width.
  Preserve the outer scope and complete trailing components where possible,
  otherwise replace the middle of a long identifier with `…`. If different
  names in a column would look identical, retain both in full. Use
  `--full-names` to disable shortening. Full identifiers can wrap. Keep
  quantities, paths, source expressions and machine identifiers intact.
- `--locale en` and `--locale sv` select translated labels and diagnostics.
  Without a flag, consult LC_ALL, LC_MESSAGES and LANG in order. Preserve
  source text, identifiers, decimal points and machine field names.

| Option | Effect |
| --- | --- |
| Default | Give the question, intervention, direct conditions and result. Preview the first 16 recorded cases and report the full retained count. |
| `-q`, `--quiet` | Suppress progress and background. Keep findings, counterexample evidence and diagnostics. |
| `-v`, `--verbose` | Include inherited fixed inputs, all retained cases and the binding phase. Mutually exclusive with quiet. |
| `-vv` | Also show wall time for each visible human phase, including output done before the next phase. |
| `--assumptions` | List declared model premises with category, revision, source and origin when present. Declaration alone establishes neither activity nor necessity. |
| `--explain` | Include fixed inputs, removal witness bindings and numbered derivation steps where applicable. A study can request removal evidence itself. |

## Channels and lifecycle

| Format | stdout | stderr |
| --- | --- | --- |
| `--format human` | Localised report | Progress on an interactive terminal and diagnostics |
| `--format json` | One result document | Diagnostics and explicitly requested progress |
| `--format jsonl` | One versioned event per line, including lifecycle and progress | Diagnostics |

Leave one blank line between the main report heading and its body.
Keep a multiline heading together. When a section contains several
tables, leave one blank line between tables. The first table follows
the section title directly and the last adds no trailing blank line.
Separate informational hints from surrounding content with one blank
line on each side. Reuse section spacing and omit the final gap when
a hint ends the report. Show one preview hint per field group, after
the values and their types.

Use a labelled horizontal rule between sections of a human terminal
transcript. Leave one blank line above and below each rule, counting any
blank line already supplied by the diagnostic renderer. The rule fits the
layout width up to 80 columns. Every command with progress follows the
same order.

1. Show work as it happens, ending with `Finished` and elapsed time on
   success or `Failed` on error.
2. On success, separate the **Report** from visible progress. On failure,
   skip the report.
3. Give **Warnings**, **Errors** and **Notes** their own rules as severity
   changes. Preserve diagnostic order and omit empty sections.

The rules travel on stderr. Redirecting stdout preserves the report alone.
Use `--progress always` to reproduce the terminal layout in a combined log.
Machine frames have no visual separators. The JSON Lines `finished` event
still comes last.

Progress uses Cargo-style persistent phase lines. Only announce work the
command enters. After 250 ms, counts can update at most ten times per
second at file, 256-case, 256-branch or 256-transition boundaries. Display one temporary line on
interactive terminals and clear it before emitting proofs, changing phase
or finishing. Suppress fabricated percentages. A short job can finish with
no intermediate counts. Time comes from a monotonic clock and has no
economic meaning.

`--progress auto` enables human progress for terminal stderr outside
`TERM=dumb` with human diagnostics. JSON Lines includes progress even in a
pipe. `--progress never` or quiet removes phase and count events, keeping
the JSON Lines lifecycle. `--progress always` enables progress in logs.
Plain or redirected progress uses separate lines.
`--diagnostic-format json` independently selects JSON Lines diagnostics on
stderr. With explicit progress on stderr the workflow frames there also
use JSON and can be distinguished by `event`. For scripts that expect
only diagnostic objects on stderr, use JSON Lines results or disable progress.

Exit 0 means the command ran successfully. A refutation, empty eligible
set, open obligation or incomplete search can all be valid results.
Inspect the finding. Exit 1 indicates an execution, input or output error.
Argument errors use Clap's exit 2 before the workflow starts. Consume both
channels concurrently. A failed or interrupted process can leave incomplete
output. Discard it on failure, a missing terminal frame or a parse error.
A diagnostic can follow the final progress line. Check process status too.
Both `check` and `verify` publish requested tables before reporting success.
If publication fails, the original diagnostics precede the publication error.

## Workflow v1 for scripts and GUI clients

```sh
millrace study docs/language/examples/rebalancing.mr LotSizeEffect --format json --diagnostic-format json
millrace study docs/language/examples/rebalancing.mr FirstBuyLot --format jsonl
```

The document has `v: 1`, `command` (the subcommand name), `metadata`, ordered `items`
and `summary`. JSON Lines emits the same data incrementally. Every line
has `v: 1` and an `event`. Accept additional fields within v1. Reject
incompatible versions. Treat unknown findings as unclassified.

| Event | Additional fields | When |
| --- | --- | --- |
| `started` | `command`, `name` | First |
| `phase` | `phase`, `subject` | Compiling, binding, checking, inspecting, evaluating, preparing, running, deriving, restoring, searching or saving, in lower case |
| `progress` | `phase`, `unit` and counts | `simulation` gives tick, through and transitions, `files` carries completed and total files, `cases` carries completed attempts and nullable total, `branches` carries cumulative visits as `visited` and new `supports` |
| Command name | `metadata` | Once before the first result |
| `result` | `item` | Once per observation, in document order |
| `summary` | `summary` | Once on successful completion |
| `finished` | `success`, `elapsed_ns` | Last, including handled errors when the channel remains writable |

For example, the following is one result frame from a study recording
`m.y` for a single integer input `m.x`.

```json
{"v":1,"event":"result","item":{"kind":"case","index":0,"baseline":{"inputs":{"x":{"int":1}},"outputs":{"y":{"int":1}}},"treatment":null}}
```

### Compiler command data

- `check` gives the file count in metadata, one `module` item per supplied
  source with its path and declaration counts, then file and warning counts.
- `verify` uses the same item and summary shape for packaged modules.
- `run`, `eval` and `inspect` identify the entry module, requested name and
  declaration source in metadata. Source locations carry the path, a
  one-based line and a half-open range of UTF-8 bytes.
- Field items give `kind` (input, parameter, observation, output or result),
  `name`, `source`, authored type spelling in `declared`, resolved `type`,
  `defaulted` and `value`. A null value in an interface means no value was
  supplied or computed. The scalar tags and unit scaling below also apply
  here. A real carries a JSON number. Complex values carry real and
  imaginary components, with two numerator-denominator pairs for
  `exact_complex`. An `array` gives `shape` (row, column or matrix), `rows`,
  `columns` and flat row-major `values` in logical order even after transpose.
  Lists and records contain ordered values. A callable marker conveys
  presence only. VM addresses and handles are private.
- `run` and `eval` append `solve` items with source, method and version,
  shape, effective rank, warning flag, squared residuals in column order
  and certificate. Residuals and certificate numbers are exact arbitrary
  precision strings (`n` or `n/d`). The summary counts outputs, solves
  and warnings.
- `inspect` adds `step` items with an operation and operands followed by
  `publish` links for scalar plans, or `routine` items with instruction
  counts for procedure plans. Step and routine IDs are local to the plan.
  The summary names the plan and gives its size.

### Simulation data

**Migration from the unversioned simulation dump.** Select `--format json`
for automation. Read `metadata.manifest` for the pinned digest, take
`items[].record` in order for the former trace and find the final state
in `summary`. Each market record now carries its matching `item.market`.
Private book heap positions, cursors and lookup tables are omitted.
`--format jsonl` gives the same observations and summary plus workflow
events. The Python host acceptance check compares these records against
the privileged host view.

- Metadata includes module, start, inclusive horizon, ticks per second,
  trace retention, actors, routes, accounts, claims, state declarations,
  instruments, positions, tickets, units and scales. A missing scale
  preserves storage units. Prices and balances remain exact integers.
- Each item includes the original runtime record, delivery `identity` and
  optional `related` identity for queued, routed or cancelled deliveries.
  Use `identity.id` (decimal string) when joining in JavaScript. The
  numeric ID and other integer fields require lossless 64-bit parsing.
  `origin` is `input`, `calendar` or `generated`. `number` is the offset.
  Market decisions identify orders, fills, deferrals and settlements.
- Summary gives tick, last batch, pause status, pending delivery count,
  retained record count, balances, state, posted flags, resources, market,
  realisation, process values and solver evidence. Market data includes
  public order fields, trades and solution values. Without trace retention
  the latest retained solution events appear under `current_solutions`.
- Progress counts completed steps during this invocation. Result records
  cover the complete retained history, including a restored prefix.
  Publication follows successful execution and any requested checkpoint
  save. JSON Lines buffers the retained records in bounded writes. Progress
  and completion frames flush immediately. Metadata and summary can still
  be large for a large economy. Paths, wall times and resume details stay
  outside the reproducible document.

### Study data

- Metadata gives `module`, `name`, declaration `kind`, `request`,
  `capability`, `source` (path and half-open UTF-8 byte range), `scenario`
  inclusions, `model`, `instance`, `given`, `target`, `records`, `variable`,
  `parameter`, `premises`, `candidates`, `resumed` and `limits` (steps,
  branches, cases). Inputs and outputs are keyed by port name with local
  ID and type. Input producers can be absent, fixed, baseline/treatment,
  a set, or an interval with lo, hi and upper-end inclusivity.
- Scalars have exactly one of `int`, `bool` or `ratio` (numerator and
  denominator). Use a lossless integer parser for 64-bit components.
  Numeric types give the domain, basis factors (unit, dimension, power,
  scale) and aggregate scale. Integral powers and scales are JSON integers.
  Fractional powers and aggregate scales use reduced signed numerator
  and positive denominator fields, for example `{"numerator":-1,"denominator":2}`.
  Multiply the storage value by 10 raised
  to the negative aggregate scale to obtain the displayed quantity.
  A null scale is unavailable. Use original storage values for comparisons.
- Cases have a zero-based index, baseline and optional treatment. Each arm
  gives named inputs and evaluated outputs. Steps have a zero-based index
  and a step with operand, relation, offset and coefficient pairs, rule
  and available literal or source. The root is step zero. References
  within a rule identify substeps. A support carries a consistency row,
  removals as candidate-index and row pairs, and witnesses with row and
  input bindings. Indices are local to this study.
- Summary `finding` is one of `records`, `refuted`, `entailed`, `derived`,
  `supports`, `partial`, `empty` or `open`. `cases` counts retained cases
  (one counterexample on refutation, zero for compact support search).
  `excluded` counts skipped cases, `supports` counts proofs this invocation,
  `branches` is cumulative or null, `checkpoint` is a saved path or null
  and `diagnostics` lists codes. Inspect the declared capability before
  generalising a finding beyond its domain.

Machine results include all retained evidence regardless of preview,
locale, colour or width. The CLI writes one observation at a time after
preparation. Ordinary studies still retain the engine's case report.
Support proofs stream as the search advances. When progress shares a
display with a human report, the CLI holds up to 64 KiB of formatted
report data in memory and spills larger reports to a temporary file.
This keeps progress live through search and checkpoint publication.
The terminal completion time excludes delivery of that staged report.
A write failure during delivery still gives a failing exit status.
Single-document output
with `--save` stages to temporary storage to handle publication failure.
See the [cost measurements](../benchmarks/ux1.md).

This interface is for one command with local access to the supplied
sources. Results can contain private paths, source, inputs and witnesses.
Keep credentials and privileged sessions on the existing Host v1 channel.
The host's authentication, replay and framing remain separate.

## Research and comparison reports

A completed command can report a refutation, disagreement or insufficient
evidence. Reserve failure for a command that could not produce its report.
Show the scope of each conclusion. Preserve full-precision values in machine
results. Display signed effects as alternative minus baseline with neutral
value colour. A negative change has no universal economic interpretation.
Use the same progress, dividers, name handling and language selection as
other commands. JSON is explicit with `--format json`. JSONL carries
workflow events and results. Neither machine mode contains terminal styling.

The [comparison API](../../crates/millrace-experiments/src/comparison.rs)
distinguishes identical evidence, equivalence within declared tolerances,
differences, incompatible questions and inconclusive evidence. Compare
like units and scopes before reducing. For paired runs accumulate baseline,
alternative and within-pair differences separately. Report the sample
standard deviation of the differences divided by the square root of the
pair count. A single path has no estimated standard error. Shared random
addresses pair innovations, even when subsequent actions diverge.

| Slice | Evidence |
| --- | --- |
| UX1.6a | Shared typed results, statistical semantics and workflow phases |
| UX1.6b | Threshold discovery, model checks, empirical misses and uncertainty |
| UX1.6c | Study revisions, evaluated cases, assumptions and exclusions |
| UX1.6d | Paired simulation interventions and series comparisons |
| UX1.6e | First decision difference and supported propagation evidence |
| UX1.6f | Substitution tolerances and execution costs |
| UX1.6g | Matched examples, failure cases and architecture review |

### Reading a discovery

Run `millrace research examples/research/credit.mr`. Reproduction on a finite
domain and predictive improvement on held-out data answer different questions.
Show the training majority, percentage-point gain, exclusions, sampling design,
family and first missed prediction. A rejected vintage cannot support a score.
Use `-v` for the candidate preview and provenance, `--assumptions` for the
catalogue and `--format json` for the original replayable result.

### Study revisions

`millrace compare original.mr revised.mr LotSizeEffect` compares a study
by name. Columns are revisions. Each study may itself contain a baseline
and a treatment. Compare cases in evaluation order and show the first
difference (one-based in human output, zero-based on the wire). Exclusions
can shift alignment. Counts cover all pages. Incompatible signatures or
targets suppress arithmetic. Identical evidence refers to evaluated cases,
declared premise context and proof evidence, never arbitrary program equivalence.
`--export path.json` publishes the Host comparison exclusively.

Studio's **Compare study** requests the same verdict for its pinned
baseline and current revision. Both clients default to 1,024 derivation
steps. Use `--steps` to change this budget. An unfinished derivation has
an open finding even when it contains proof steps. Comparing two open
findings cannot establish identical evidence.

### Paired simulation

Run `millrace compare examples/sundvik/experiments.mr PayrollBridge` to pair a
source policy with its declared baseline. The default horizon is the full
calendar year. `--seed` applies to both arms.

For external inputs run `millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json`.
Supply the baseline via `--manifest` or the adjacent JSON. The policy names
a distinct arm and maps JSON pointers to replacements of existing scalar
settings under economy services, parameters, clocks or provider. Values use
manifest storage units. Both arms compile against one snapshot. Scenario,
seed, group, sampling period and requests stay fixed. Only named scalar
economy metrics with untraced retention are eligible. The first pair uses the
manifest replicate unless overridden by `--first-replicate`.

Use `--bundle rent.mrb` on a paired comparison to capture the project,
resolved job, policy, horizon, random coordinates, pairing options and
expected result digest. Replay with the same executable in a clean
directory. Name the experiment, or the policy arm for an external job.

```sh
millrace compare examples/sundvik/experiments.mr RentBuffer --bundle rent.mrb
millrace compare rent.mrb RentBuffer
millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json --bundle policy.mrb
millrace compare policy.mrb tight --format json
```

Changing the execution settings on replay is an error. The comparison
checks the entire result before displaying or exporting it. Substitution
timings are measured again and excluded from equality. Transitions,
peak pending work, tolerances and decisions must still match. Archive
creation writes one new file exclusively. Use a separate replay for
table export. The bundle contains source and configuration, including
external policy values. Share it only with authorised recipients.
Checksums detect drift. They do not authenticate the author.

External comparisons default to one complete period. Both `--for` and
`--through` must end on a complete period. For example, use `--for 1w`
to compare seven daily periods. Sum flows and take final stocks or last-period observations,
never carry an absent close forward. Exclude missing pairs per measure and
show their actual denominator. `--replicates N` runs consecutive pairs. A
paired standard error estimates simulation noise under independent replicates.
It cannot capture model error. Human reports convert scales, omit fully
unchanged measures until `-v`, and show alternative minus baseline.
JSON, JSONL and `-o` effects use storage units with explicit decimal scales.
The manifest records source and input digests. Preserve inputs for replay.

### Decision evidence

`--explain` merges committed batches for the **first pair** by tick and
batch, then compares market and payment actions by route (including stable
family keys) and occurrence within the route. Show up to eight differences.
Simultaneous actions have no inferred causal order. A missing action differs
from rejection. Fill and settlement markers compare occurrence, not trade
identities or notional. Aggregate amounts come from the series.

A sending route is evidence from the same run's queue or routing record
joined to the recipient delivery. Delivery numbers never pair different runs.
Missing links remain unknown. Later decisions are observations. Neither a
send nor temporal ordering proves the policy caused a particular decision.
The only additional live history needed is outstanding sends and the current
batch per arm. Unexplained runs keep one active execution at a time.

### Substitution assessment

`--substitute ROLE=MODEL` compares the original and a compatible role replacement
under **both** policies. Supply repeatable `--tolerance 'METRIC=BASE,RESPONSE'`.
Use nonnegative display units or a percent of the absolute reference mean
for BASE. RESPONSE is an absolute bound in the metric's display units.
Only declared metrics determine the verdict. Absent limits yield descriptive
results. Unknown metrics, repeated criteria and non-finite bounds are errors.

Use complete quartets. For reference outcomes (A, B) and replacement (C, D)
the signed errors are C − A and (D − C) − (B − A), computed before conversion
or averaging. Show the mean and paired standard error of each error.
Equivalence requires complete coverage and both absolute mean errors within
the inclusive limits for each selected metric. A percentage of a zero baseline
is undefined. Any established breach fails, otherwise unresolved criteria
remain inconclusive. This is a check on measured means, not an equivalence
test on the population.

Cost is descriptive. Alternate execution order across replicates. Count total
transitions, maximum queued deliveries in one run and wall time over both
policies including VM preparation, archive I/O and any necessary resampling.
Exclude initial compilation and report publication. A queue count is not
resident memory. Avoid ranking implementations from a single timing.
`accuracy` and `costs` are available in CSV and Parquet.
