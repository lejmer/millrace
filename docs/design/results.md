# Result v1

The [projection](../../crates/millrace-protocol/src/projection.rs) exposes
the latest successful batch of one run. Its instance IDs and typed output
columns are borrowed slices in selection order. Each output carries the
authored root, expression and type. Positions are zero-based. Repeated
selections of the same instance have distinct positions. The sequence
counts successful activations, including empty ones, starting at 1.

Ask for `project_results(&run, 1)` and then `explain(position)`. The
[decision](../../crates/millrace-protocol/src/decision.rs) owns a snapshot
of that occurrence across all requested roots. Keep it with the identity
of the run and its model revision. The caller supplies that context in M1.
A sequence or instance alone is insufficient to identify a decision across
runs. There is no durable history or host session in this version.

## Evidence and visibility

The runtime retains committed input values even if the caller changes
the population before requesting an explanation. The selected decision
is reconstructed from these values, fixed bindings and the immutable
plan. The evaluator checks the guard first, visits only the selected
arm and caches each result once. Every reconstructed output must equal
the corresponding committed value exactly.

The trace joins the dependencies of all roots. Start at one output and
follow only its operand edges to find its own dependencies. Two references
to the same expression denote distinct uses in their respective operand
positions. For a closed venue, the lots root requires the guard and zero
arm. The shares root still reads shares per lot. Neither uses the price.
A domain check on a bound column does not imply a realised read.

The trace describes one execution. It does not establish that a premise
is necessary for a claim or sufficient across a range of interventions.
Resolve each assumption ID and revision against the matching catalogue.
An input's realised value can change while its premise revision stays
fixed. The example prints the catalogue name and statement beside it.

V1 covers readable model inputs. A restricted binding prevents projection.
A request can also fail with an unsupported version, no commit, an
unknown position, a replay error or a divergent output. These failures
leave the run unchanged. Keep this research projection with a host
authorised to inspect both decisions. Use [recipient views](restore.md#inspection-and-comparison)
for participant disclosure.

## Comparing one premise in M2.5e

Call `left.compare(&right, position, premise_id)` on two readable
projections. The [comparison](../../crates/millrace-protocol/src/comparison.rs)
covers a controlled intervention in one selected decision. It owns
both verified decisions, so subsequent activations cannot change the
answer. The caller retains the run and model revision identities.

1. **Assignment.** Require the same instance at this selection position,
   the same ordered expressions, operand uses, roots, input identities,
   types and scheduled origins. Other assignments must agree, including
   the frozen values behind skipped arms. A different background or
   instance fails comparison. The named premise must change in revision
   or effective value. Its two `PremiseValue` records preserve ID,
   revision, type and exact value, including fixed bindings and unused
   assignments. Only realised reads appear in `Decision::inputs`.
2. **Computation.** Replay both decisions with `explain` and check
   every committed output. Merge the realised steps by expression ID
   in shared dependency order. A different value or branch choice at
   the first common changed definition sets `first_effect`. A switched
   branch can change the path even when both arms produce zero. Each
   trace names the selected operand and the side taken. Steps present
   on only one arm are never paired with unrelated steps. A changed
   input alone leaves `first_effect` empty.
3. **Observable.** Ask `pair.observe(Observable::Value(root))` for the
   two exact results or `pair.observe(Observable::Positive(root))`
   for two strict positivity tests on a quantity. Both return baseline
   first. Unknown roots and Boolean positivity queries fail explicitly.
   Further questions reuse the evidence without replay.

The first effect covers the union of selected roots. A changed step
can leave a particular observable unchanged. In the [lot example](assumptions.md#a-different-question-about-a-particular-decision)
the desired adjustment stays at SEK 60 for the 0.50% shock. The cost
per lot changes first. Two lots become one, two shares remain two,
and the order is still present. The same change removes the order
at 0.40%. A closed venue skips both lot pricing and rounding.

This is evidence about the supplied pair. The API does not infer a
unique cause across different models, align reordered plans, or prove
necessity. The comparison is an in-process API. Each underlying decision
retains the existing v1 JSON representation.

## JSON contract

`Decision::write_json` writes one UTF-8 object. The example emits only
that object and a newline on stdout with `--explain POSITION --json`.
Use a buffered writer. Discard incomplete output on an I/O failure.
A reader should reject an unsupported version or unknown operation,
domain or unit and ignore additional optional fields within v1.

| Field | Meaning |
| --- | --- |
| `version` | JSON number 1 |
| `sequence`, `position`, `instance` | Decimal strings identifying the occurrence in its run |
| `outputs` | Array in root order. Each entry has `root`, `expression` and a typed value |
| `inputs` | Realised reads with `input`, a typed value, optional `column` and optional `assumption` object containing `id` and numeric `revision` |
| `steps` | Realised definitions in dependency order with `expression`, `op`, operands and a typed value |

Identifiers are unsigned decimal strings. Omitting `column` denotes a
fixed value. A direct input has no `assumption`. Each operand is an object
with exactly one reference, such as `{"input":"7"}` or `{"expression":"11"}`.
Plan slots, instruction addresses and register numbers never cross this
boundary.

| Operation | Operand fields |
| --- | --- |
| `zero`, `one` | None |
| `add`, `subtract`, `multiply`, `divide`, `max`, `greater` | `left`, `right` |
| `floor` | `operand` |
| `branch` | `guard`, Boolean `taken` (true selects the true arm), `selected` |

Every typed value has a `domain` and `value`. A `boolean` uses JSON true
or false. An `integer` uses a signed decimal string. A `rational` uses an
object with decimal strings `numerator` and `denominator`, reduced with a
positive denominator. This keeps 64-bit integers exact in clients that
otherwise parse numbers as binary64.

Quantities also have a `unit`. Use `scalar` for dimensionless values,
`money` with `currency` (SEK or EUR), `price` and `cost_per_lot` with
both `currency` and `instrument`, or `shares_per_lot`, `lots` and `shares`
with `instrument`. Value scale follows the model's binding convention.
The fund uses öre for SEK amounts and prices, and fractions for weights.
For example its SEK 48 adjustment is represented by this output entry.

```json
{
  "root": "101",
  "expression": "6",
  "domain": "rational",
  "unit": "money",
  "currency": "SEK",
  "value": {"numerator": "4800", "denominator": "1"}
}
```

## Paired decisions in M3.3

[Validate the design](../../crates/millrace-experiments/src/design.rs)
against the complete selected plan. An intervention replaces a column
assignment for one named, revisioned premise. Every other input is frozen.
Explicit holds pin the revisions the caller expects. Reject contradictory
instructions, stale pins, aliased changes to another premise, invalid
values, unknown targets and scheduled models. A fixed rule change that
needs recompilation remains available through the two-plan comparison.

Walk the target's value dependencies through the guard and both arms.
`MR-W001` means no structural path in this decision. `MR-W002` means
all structural paths from the intervention to the selected value cancel
on successful executions. It recognises subtraction or strict comparison
of an operand with itself and a guard choosing between identical operands.
The latter still depends on the common arm. Preserve the structural path
flag, checked arithmetic and both executions. A reachable path
can still produce the same result twice. Admission checks can reject the
trial without computing the target. An intervention on a rule relevant
only to admission can therefore still produce a no-path warning.

[Start a pair](../../crates/millrace-experiments/src/pair.rs) with the
prepared plan, a support analysis and one population. Match the plan
against a fresh selection of the same roots from the proof snapshot.
Keep two private simulations, one worker each, and share immutable
prepared code. For each requested row, compare frozen assignments and
replay both complete decisions. Match both cases to the fixed query
background and a certified region. Only then return a trial with the
warning, changed premise, first downstream difference, both traces
and the supporting derivation. A failed side yields no trial. The two
private sequence counters need not advance together after a failure.
Only independent single decisions are supported. Stateful continuation
requires a common committed boundary and the M2 branching contract.

For repeated trials pass caller-owned `ComparisonScratch` to `run_in`.
A borrowed trial cannot outlive the next mutable use of the scratch.
Call `capture()` to retain an independent copy. Use `run` for one owned
result. A single scratch holds two trace buffers and one replay stack
with its value tables. Drop the scratch to release its high-water capacity
after a sweep. A failed operation never returns an old comparison.

## Research records in M3.4

The [writer](../../crates/millrace-protocol/src/research.rs) streams
one UTF-8 object per call. The [example](../../crates/millrace/examples/research.rs)
writes one object per line. Buffer the sink, discard incomplete lines
and reject unknown schemas, versions, kinds, operators or proof rules.
IDs and quantities keep the decision format's exact encodings. Fixed
assignments on a rejection can preserve unreduced input fractions.
Ratios in the evaluated trace use canonical form.

Every record carries `schema = millrace.research`, `version = 1`,
`model_revision`, `experiment`, `observer`, `horizon`, `kind` and
`diagnostics`. The latter contains stable code and outcome pairs. The
trusted host authenticates the reader, assigns the revision and experiment
IDs and creates one [session](../../crates/millrace-protocol/src/research/session.rs)
per operation. Keep the matching catalogue and graph. The session binds
the immutable scope before execution. Each new attempt needs a fresh
session, including after failure. Only the original session can write
its opaque envelope. Check revocation and identity before each write.
A participant, another session with identical numbers or a revoked
grant receives no bytes. Revocation cannot recall earlier writes.

The [host API](../../crates/millrace/src/research.rs) takes the authorised
input IDs. `compile_research` reads fixed bindings from the failing model.
`activate_research` copies the selected inputs at the failing physical
row before the next edit. A successful activation publishes normally.
`capture_open` and `capture_observation` bind the proof or observation.
`PairedRun::run_recorded` lends evidence from the same execution through
the scratch borrow. Call `session.write_json(&envelope, sink)` without
supplying header fields or assignments. The host retains exclusive
control of session creation, low-level producer APIs and sink selection.
The format does not authenticate a remote party or provide transport.

| Kind | Evidence |
| --- | --- |
| `rejected` | `MR-C005`, conflicting assignments, exact operands, root and premise revision, no plan and null run |
| `aborted` | `MR-R004`, the same comparison evidence, instance and physical row, no publication |
| `open` | `MR-O001`, query, bindings, unresolved comparison, reason and step budget, null conclusion |
| `observation` | Complete analysis with per-premise status for the supplied partial observation |
| `pair` | Optional `MR-W001` or `MR-W002`, target, structural path flag, both intervention assignments, first effect, prediction and trace for each decision, and the complete supporting analysis |

Each query compares a named output and expression to a typed minimum.
A binding with `fixed` belongs to the background. The domain names the
variable, parameter values and Boolean guard. Read the parameter input ID
from the query. A step compares its operand to offset plus coefficient
times the parameter. Follow `equivalent`, `select`, `either` and `both`
edges by local step index. Leaves are `known`, `input` or `open`.

Restrictions use axis or constant terms. A false guard satisfies the
implication. `premises` reports each reference and its role. Unknown and
inapplicable observations omit compared values. A candidate violation
preserves the valid decision. In `classification`, array position is
the subset mask, with bit zero referring to the first candidate. Each
minimal support includes an inhabited witness and a counterexample per
removed bit. The threshold prediction would fail if an admitted case
with the same background and observation point produced a different
truth value for the query. The claim concerns submission under the model.
It says nothing about fills or empirical predictive power.

The [independent reader](../../crates/millrace/examples/read_research.py)
uses rational arithmetic, the exported derivation and restriction terms.
It checks both traced outcomes and the five single deletions. The
[export measurements](../benchmarks/experiments.md#research-export)
include both a warning and a successful pair without a warning.
