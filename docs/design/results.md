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
The warning means no structural path in this decision. A reachable path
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
