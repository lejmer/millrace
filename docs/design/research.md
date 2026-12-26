# From a mechanism to a falsifiable prediction

The question in the [credit example](../../examples/research/credit.mr)
is whether a desk grants a loan. The mechanism knows the desk's funds.
An observer sees a disclosure. Treating those quantities as interchangeable
is a separate, testable assumption. A model proof can survive the failure
of that assumption.

## Reproduce the study

Run the [CLI example](../../README.md#discover-and-test-a-prediction).
Keep the original module, the [JSON job](../../examples/research/credit.json),
the returned report and the exact Millrace revision together. The emitted
file reproduces the model claims. Replaying the empirical comparison also
requires the dataset and procedure in the job.

| Evidence | Expected result |
| --- | --- |
| `--assumptions` | `ValidReserve` revision 2 and `desk.reserve` revision 1 |
| `ranked` | Ten distinct candidates. The proposed cut of four fails at three. |
| `selected` | Lend at three or above. Both sides have admissible cases. |
| `AboveCut` and `BelowCut` | Two and three eligible cases respectively, no counterexample |
| `status.Evaluated.holdout[7]` | At tick 24, disclosed funds are four. The loan is denied at 25. |
| `refuted` | True. One miss suffices to refute perfect prediction on the observed population. |
| `beats_null` | False. Four fewer errors across twelve decisions do not clear the corrected bound. |

To reproduce the look-ahead check, change `dataset.features[4].available`
from 10 to 11 in a copy of the job. The result is `RejectedData` with
`Future(10)`. The correction to tick 24 published at 27 is different.
There was a valid earlier disclosure, so the join keeps revision 1.
Set `context.known` to 110 to see the revised reserve of three and the
new cut of four. That later knowledge also disqualifies this holdout.

## Which assumptions apply

The [register](../../crates/millrace-assumption-resolver/src/register.rs)
indexes immutable [rules](../../crates/millrace-assumption-ir/src/register.rs).
The frontend supplies code premises and scalar defaults from the bound
model. Code predicates retain their declaration ranges and continue through
ordinary model checks. External rules bind other inputs by port name.
The varied input comes from the domain. The `code.` namespace is reserved.

A rule applies when `start <= effective < end`, `available <= known`
and every specified selector matches the entity, information set and
observer. For one stable ID, the latest eligible revision wins within
the interval. Revisions must preserve the target, priority and selectors,
with nondecreasing availability. Different IDs competing for a target
must agree on units. Overlap requires higher priority and an explicit
`overrides` entry for each displaced ID and revision. Otherwise resolution
fails with both origins. Rebuild the index on a new revision and retain
old source snapshots for historical code.

Use `--assumptions desk.reserve` for a substring search. The Rust API
also exposes consumers of a declared dependency. Descriptions, evidence,
calibration references and alternatives document a choice. They cannot
establish its truth. This local API trusts the job author to supply the
observer, historical data and permissions. Do not serve raw jobs or
privileged comparisons to untrusted clients.

## What counts as a proof

[Research APIs](../../crates/millrace/src/inference.rs) live under
`millrace::inference`. `Quantifier` borrows an ordered domain and retains
the first witnesses for each outcome. Contradictions, false guards,
undefined operations and unknowns have distinct evidence. An unfinished
scan or an unresolved applicable row leaves the conclusion open.

For a finite, defined partition, a support needs a positive row satisfying
all selected premises. Each negative row must violate at least one.
Removing a member must expose a negative row satisfying every remaining
member. `Search` branches only on violated predicates of a surviving
negative row. Earlier siblings are excluded in later branches to avoid
duplicate extensions. Losing the last positive row or the last possible
deletion witness is irreversible under added premises. These are sound
pruning conditions. `Proof::verify` checks the three obligations directly
on the supplied partition, independently of the search order.

Written `find minimal supports` queries use the same search. A
`PartialSupports` result retains proved certificates and the owned
frontier. Resume with `advance`. The subset budget counts visited
branches. Cancellation during a scan rechecks that branch on resume.
Keep the original case order when interpreting witness indices.
Preprocessing failures or interrupted case construction require rebuilding
the partition. An interval sampled only for counterexamples stays open
if none is found. A proved partition or exact finite enumeration has a
different capability. No finite proof implies a result off its domain.

## Sensitivity and interventions

`sensitivity::differentiate` takes a validated selection, root, varying
input, column values and definition budget. The perturbation moves every
alias of the same rational column. It holds other columns fixed and
returns output and input units, exact value, left and right slopes and
active derivation steps. The rule for a repeated operand preserves both
uses of `x * x`. At a maximum tie take the smaller left slope and larger
right slope. Thus `max(0, -x)` has slopes −1 and 0 at zero.

The result describes the local continuous extension. Check feasibility
of the perturbation separately. An integral floor boundary, comparison
tie, unsupported active operation, zero divisor, overflow or exhausted
budget cannot silently produce a smooth answer. For a discrete intervention,
rerun both settings and take the checked difference. See
[LotSizeEffect](../../docs/language/examples/rebalancing.mr).
For `1[U < p]` with a fixed uniform draw and interior probability, the
pathwise slope is zero away from equality and undefined there. The mean
is `p` and its derivative is one.

`interventions::Prepared` validates named arms, held targets, coupled
changes and driver groups. Each arm starts from the same scenario.
Edits cover event timing, scalar inputs such as a funding assumption,
venue fees and replacement policies. All arms observe the same increasing
tick grid. A switch after a tick affects subsequent work only. Shared
drivers retain the realisation. Independent groups must be distinct.
Policy-only arms sharing the initial plan reuse one checkpoint at the
earliest switch. Other arms run from their own initial state.

The callback borrows both complete traced runs, the declaration, first
trace difference and tick-major measure arrays. Copy only evidence that
must outlive the callback. In the [deadline test](../../crates/millrace/tests/research/arms.rs),
moving the bid earlier leaves six units at tick six with fixed policy,
three with adaptation. Final cash is four and 307 respectively. A
realised contrast is conditional on the coupling and the chosen policies.

## Numerical controls

[Statistics](../../crates/millrace-numerics/src/statistics.rs) uses
finite binary64 values. Pin settings, data, bounds, random addresses and
the sampling model with each application. See the executable
[controls](../../crates/millrace/tests/research/methods.rs).

| Method | Conditions and evidence |
| --- | --- |
| Integration | Nested trapezoids, compensated midpoint sums and Simpson extrapolation. For smooth functions the successive difference divided by 15 estimates error. It cannot certify smoothness. |
| Optimisation | Golden section on a finite closed interval with a strictly unimodal objective. Test endpoints and return final bracket width and evaluation count. |
| Calibration | Linear regression with intercept and bounded slope. Centre the moments and recompute residuals. A constant predictor fails identification. Slope SE requires an interior fit, more than two points and independent homoscedastic residuals. |
| Monte Carlo | Stream independent replicates by index. Return the sample mean and sample standard deviation divided by the square root of the count. Failed draws abort the estimate. |

## Discovery and empirical testing

Version 1 accepts a static model with a dependent Boolean output and
one varying dimensionless integer input. Supply 2 to 65,536 distinct
increasing points and bind remaining integer or Boolean inputs. The
prepared VM evaluates the original mechanism. `Discovery` sees only the
resulting points and optional proposals. It accepts further hints between
slices. Each hint and each direction at a domain cut costs one budget
step, including duplicates. A separate cap bounds unique retained proposals.
Rank by error count, then cut and direction. Keep the first mismatch.
Only complete exploration can select an exact nonconstant rule.
The CLI restarts a job. Rust callers can keep the live search cursor.

The frontend appends a proxy model, bound scenario and two hypotheses,
reparses and rebinds them, and checks the proxy against the selected
rule at every point. It also executes both hypotheses on the original
model. A conflicting generated name or replay failure blocks publication.
`--emit` requires a fresh destination. `Incomplete`, `NoMatch` and
`SimulationOnly` distinguish unfinished search, no eligible rule and
absence of an observable test. The fingerprint covers the typed job and
the ordered source IDs and texts. It is an input identifier, not a build ID.

Adapter 1 expects a named population, vintage, predictor, outcome,
integer unit, decision ticks, positive horizon, split and evaluation
cutoff. The proxy must have a rationale and match the observer and
dataset. Freeze model knowledge and effective time before the split.
For decision `t` select the highest eligible revision at exactly `t`
known by then. Select the binary outcome for `t + horizon` known strictly
before the split for training, or by `as_of` for validation. Reject
overlapping holdout horizons, crossing training labels, future-only data,
invalid revisions or features outside the tested domain. Missing values
either fail or produce recorded exclusions. No imputation occurs.

Fit a constant majority prediction on training outcomes, choosing false
on ties. The paired improvement is the null error minus the proxy error,
averaged over the holdout. Each difference lies in [−1, 1]. For independent
held-out observations, a one-sided Hoeffding bound and union bound give
a radius of `sqrt(2 * ln(family / alpha) / n)`. Count every unique
proposal plus declared earlier trials. Require gain strictly above the
radius. Without declared independence the report omits the radius and
withholds a positive conclusion. Disjoint horizons alone cannot establish
independence. The family must cover all prior looks and be fixed without
using holdout outcomes. Adaptive reuse needs fresh validation data.
Exclusion can change the population. No result here establishes causal
identification or tradability.
