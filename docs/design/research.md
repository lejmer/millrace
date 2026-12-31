# From a mechanism to a falsifiable prediction

The question in the [credit example](../../examples/research/credit.mr)
is whether a desk grants a loan. The mechanism knows the desk's funds.
An observer sees a disclosure. Treating those quantities as interchangeable
is a separate, testable assumption. A model proof can survive the failure
of that assumption.

[M10.6](empirical-data.md) plans typed data sources, reusable samples,
estimation, calibration and hybrid execution. Keep the point-in-time
decisions below as regression controls for that work.

## Reproduce the study

Run the [credit desk example](../../examples/README.md#discover-and-test-a-prediction).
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

### Supply a projected observation file

Use `research --observations <path>` with a `.parquet` or `.csv` file.
Keep the decision calendar, split, vintage, units, missing policy and proxy
in the manifest. Set both `dataset.features` and `dataset.labels` to
empty arrays. Supplying rows twice is an error. For the credit control,
copy [credit.json](../../examples/research/credit.json) to
`target/desk.json` and empty those arrays. Then run

```sh
millrace research examples/research/credit.mr --manifest target/desk.json --observations examples/research/credit.csv --format json
```

[credit.csv](../../examples/research/credit.csv) lists `feature` before
`label` in the text column `role`. Within each role sort by integer
`event` then `revision`. Include integer `available` and a nullable integer
`value`. Use the job's tick unit. The host pins the projected snapshot
including raw bytes and mapping in `observations_sha256`. All revisions
reach the trusted scorer, which applies separate decision, training and
scoring cutoffs. The CLI regression compares every selected vintage,
threshold, exclusion and counterexample with the inline control.

The [Sundvik runner](../../examples/python/sundvik/README.md) creates
this pair directly. Replaying one training year and eight historical
simulation replicates through both CSV and Parquet retained the cut below
60, 12 training months and 96 held-out months. Payroll had zero misses.
Spending had 26. The holdout comprises eight independent blocks.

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
also exposes consumers of a declared dependency. The full catalogue
links input targets to code premises from their validated expressions.
A consumer lookup resolves both endpoints for the supplied context.
The run report separates structural reads for `output_dependencies`
and `contract_dependencies`. Its `assumptions` retain their selected
bindings, shared predicates and transitive declared dependencies.
A superseded or invisible required ID blocks the job. A dormant input
can remain unbound. Sharing an operand is weaker than proving a premise
necessary. Use the support search for the latter.

Descriptions, evidence,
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

### Streaming and restarting a support search

Follow the [CLI setup](../../examples/README.md#run-the-examples) and run from the repository root.

```sh
millrace study docs/language/examples/rebalancing.mr SufficientConditions --branches 1 --save target/lot.cursor
millrace study docs/language/examples/rebalancing.mr SufficientConditions --resume target/lot.cursor
```

Use a fresh save path. The CLI writes proofs as they are found and
reports the count **for the current slice** at the end. Retain the output
of each successful slice. The cursor does not include earlier answers.
A saved frontier binds to the study name, ordered source bytes and
ordered truth partition. The next process rebuilds the partition and
checks the cursor before emitting any proof. Changing even a comment
requires a fresh search. Save and resume apply to support queries only. An unfinished slice
reports `MR-O002`. A stale or damaged cursor reports `MR-C009`.

`study::prepare_streaming` returns a `Frontier` for eligible support
queries. Keep the case axes and row ordinals, plus one rational coordinate
per row for interval partitions. Reconstruct witness inputs on demand.
`try_advance` stops at a failed sink write and retries the same proof
on the next call. The sink owns atomic publication of each proof.
`study::run` remains available for callers that require full case records.

Use `Search::checkpoint` or `Discovery::checkpoint` between slices.
Pass the same caller revision and immutable inputs to `restore`. Pin
the study, ordered candidate identities and semantic revision in this
key. Support restoration reconstructs masks from the active stack.
Discovery restoration rebuilds scores from the supplied model points
and interleaved hints. Cursors are local, versioned data for trusted
writers only. A matching checksum detects corruption but cannot
authenticate who supplied the file.

### Several varying inputs

The Rust [grid API](../../crates/millrace-hypotheses/src/grid.rs)
constructs both directions of every nontrivial cut on each integer
axis. Each axis names a port, its compiler type and sorted distinct
storage-unit values. Singleton levels hold an input fixed. `Grid::new`
bounds both row count and total predicate evaluations before materialising
the partition. `discover_grid` checks type compatibility, prepares the
Boolean output once and evaluates the Cartesian product through the VM.
Cancellation during construction returns no partial partition.
The resulting `Search` has its own branch budget.

For funds and reserve both in {1, 2, 3}, `funds > reserve` has three
deletion-minimal sufficient conjunctions. The strongest, `funds >= 3`
with `reserve < 2`, still needs both conditions. Deleting a condition
differs from weakening it. The [test](../../crates/millrace-frontend/tests/feedback.rs)
replays each proof, checks coverage at all nine points and rejects a
mismatched currency dimension. These are simulation findings. The
written empirical adapter still requires a single observable predictor.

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

Within one preparation, identical effective edit sets reuse the same
compiled plan. The cache key includes the random group, fixed edits and
current response bodies. Switch times and arm names stay on the path.
`Prepared::compile_bounded` caps the number of distinct configurations
including the baseline. Exceeding the cap fails before evaluation.
`distinct_plans` reports the actual count.

The callback borrows both runs, the declaration and tick-major measure
arrays. `first_measure` identifies the earliest different selected value
by tick and measure index. `compile` requires trace retention. With
`compile_bounded` and tracing disabled, `traced` is false and `first`
is unavailable. Equal samples say nothing about intermediate events.
Copy only evidence that
must outlive the callback. In the [deadline test](../../crates/millrace/tests/research/arms.rs),
moving the bid earlier leaves six units at tick six with fixed policy,
three with adaptation. Final cash is four and 307 respectively. A
realised contrast is conditional on the coupling and the chosen policies.

## Numerical controls

### Constrained nonlinear fits

`millrace_numerics::statistics::nonlinear` accepts a deterministic
residual and its Jacobian row in physical parameter order. Divide
both by the same known noise scale when fitting independent Gaussian
observations. The cost is the sum of squared residuals. Use an explicit
start, finite box, positive projected-gradient tolerance and evaluation
budget. The solver sizes its reusable workspace from the parameter
count. The triangular factor takes quadratic space. Streaming rows
avoids storing the complete Jacobian.

Each pass scales the Jacobian by box widths and updates a triangular
factor with Givens rotations. The damped Gauss–Newton step freezes
outward components at active bounds, projects the trial onto the box
and accepts a strict decrease. A pass uses quadratic parameter scratch
and no per-row allocation in the solver. Each objective call can fail
or signal cancellation. Repeated passes must see identical data and,
for simulated objectives, the same pinned draws.

The stopping statistic is the infinity norm of the projected gradient
of half the cost in box coordinates. A successful result records local
stationarity. Check multiple starts and residuals before interpreting a
solution. The Frobenius condition estimate is for the scaled Jacobian.
Reject unresolved rank, nonfinite arithmetic, stagnation and exhausted
budgets. The inverse local information uses physical coordinates and
includes cross terms. Its interpretation as an approximate covariance
requires the stated noise model and local linearity. Omit it at an
active constraint. A spread used as a fitting weight alone gives no
sampling uncertainty guarantee.

```sh
cargo test --locked -p millrace-numerics --test nonlinear
```

### Risk-neutral European controls

`millrace_numerics::statistics::pricing` takes spot and strike in one
common scale, positive time to expiry in years and constant annual
continuously compounded cash and dividend rates. Supply a consistent
year fraction and a fixed cash numeraire. The pricing law uses no
historical drift. No transaction costs, discrete dividends or exercise
before maturity enter this control.

Each conditional discounted terminal price has the form
`A exp(v Z - v²/2)` with standard normal Z. Compare it to
`K exp(-r T)` to compute the discounted call or put payoff.
The base prepaid spot is `A = S exp(-q T)`. There are three laws.

- Diffusion uses `v² = sigma² T`.
- Regime volatility starts at the base level. At time h it switches
  independently to a higher level with pricing probability p. On that
  branch integrate the base variance until h and the high variance
  afterward. The event is common across expiries.
- A jump at h multiplies spot by `1 - loss` with pricing probability p
  and `1 + loss p / (1 - p)` otherwise. Its expected multiplier is one.
  Exercise at h includes the jump. Earlier exercise sees no jump.

A supplied uniform chooses the event and an independent normal supplies
the terminal innovation. Reuse these draws for paired law comparisons
at one maturity. Distinct maturities require a joint path construction
for path-dependent payoffs. The analytic calculation integrates the
conditional payoffs and mixes the two branches. Sensitivities hold the
event probability and date fixed. The controls check discounted payoff
integration, put–call parity and central price differences.

```sh
cargo test --locked -p millrace-numerics --test pricing
```

### Calibrating one synchronized chain

`millrace::calibration::Surface` prepares one entity at one economic
tick. Each sequence identifies a contract. The reader selects its
eligible revision at the declared valuation time. `Training::surface`
resolves named fields against a written sample and reuses the already
pinned snapshot. Only training data can enter either fit. Other roles
can be scored against a supplied law.

All prices and strikes use a common storage scale. Supply spot on that
scale and expiry as an absolute integer tick. The reference profile
uses elapsed seconds divided by 31,536,000 for the annual time basis.
Reject duplicate contracts, expired terms, crossed or zero-width quotes
and individual spreads entirely outside the discounted payoff bounds.
These individual checks do not certify a jointly arbitrage-free surface.

Minimize the sum of squared deviations from midpoints divided by the
respective squared half-spreads. Each fit records the pinned sample,
policy and market, initial parameters, bounds, stopping rule, conditioning,
weighted residual and spread coverage per instrument. This choice of
weights has no implicit independent observation noise model. Check
alternative starts before relying on a local solution.

The synthetic control uses spot 100, cash rate 0.03, dividend yield 0.01,
event probability 0.25 at 0.2 years, and European calls at 0.5 and 1 year.
Strikes range from 80 through 120 by 10. Recover a base volatility of
0.18 and either high volatility 0.52 or jump loss 0.24. Python's scalar
`math.erfc` produced independent reference midpoints rounded to six
decimals. The sparse test matches one option with two different laws
and demonstrates a difference on an unseen contract.

```sh
cargo test --locked -p millrace-studies --test calibration
cargo test --locked -p millrace-host --test snapshots written_chain
```

### Paired terminal simulation

Use `millrace::pricing::Experiment` with the same market, contract and
valuation for both laws. Select common draws explicitly or supply a
different independent group. For each indexed pair the stochastic driver
supplies a uniform and a normal in separate domains. In the common
construction, both models use that uniform to choose a conditional
branch and the same normal for its terminal innovation. Each law uses
its own conditional variance and prepaid spot. This is a joint law at
one expiry.

Subtract alternative minus baseline within each pair. The reported
standard error uses independent pairs as the sampling unit and covers
only Monte Carlo noise conditional on the supplied parameters. Compare
the means with the analytic controls in the same report. Parameter
uncertainty, misspecification and input errors require separate analysis.

`advance` commits an entire range or none of it. Copy the run to keep
an in-memory checkpoint. `pair(i)` reconstructs a selected draw from
the experiment and index without storing prior samples. A partial run
cannot publish a completed estimate.

```sh
cargo test --locked -p millrace-experiments --test pricing
```

### Scalar controls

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
one varying dimensionless integer input. Supply at least two distinct
increasing points and bind remaining integer or Boolean inputs. The
prepared VM evaluates the original mechanism. `Discovery` sees only the
resulting points and optional proposals. It accepts further hints between
slices. Each hint and each direction at a domain cut costs one budget
step, including duplicates. A separate cap bounds unique retained proposals.
Rank by error count, then cut and direction. Keep the first mismatch.
Only complete exploration can select an exact nonconstant rule.
The research CLI restarts a job. Rust callers can persist the discovery cursor.

The frontend appends a proxy model, bound scenario and two hypotheses,
reparses and rebinds them, and checks the proxy against the selected
rule at every point. It also executes both hypotheses on the original
model. A conflicting generated name or replay failure blocks publication.
`--emit` requires a fresh destination. `Incomplete`, `NoMatch` and
`SimulationOnly` distinguish unfinished search, no eligible rule and
absence of an observable test. The fingerprint covers the typed job and
the ordered source IDs and texts. Machine reports and datasets stream the executable
through SHA-256 once per research run and record `executable_sha256`.
Request `--format json` for the replay document. Human-only summaries
skip the executable read.
Retain that binary or its reproducible build recipe. The digest identifies
the artifact and gives no guarantee of equivalent platform behaviour.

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

### Dependence within independent groups

When decisions within an independently sampled group may be dependent,
set `dataset.independent_holdout` to false, use `missing: "Reject"`
and provide `independent_blocks` on the job. Each entry is the first
decision tick of a consecutive group. In the credit example `[10, 22]`
declares two groups of six. Starts must increase, include the first
holdout decision and refer to actual decisions. Keep nonoverlapping
horizons. Specify boundaries before looking at outcomes. Grouping by
time cannot establish that the groups are independent.

Let group sizes be `m_i`. The paired loss sum for group i lies in
`[-m_i, m_i]`. Applying Hoeffding to independent sums replaces n in
the radius with `effective_sample_size = n² / sum(m_i²)`. The point
estimate remains per decision. Six observations in each of two groups
give an effective size of two. Unequal sizes can reduce it further.
Use descriptive scores only when cross-group independence is uncertain.

### Cross-sectional validation

`Surface::split` takes an explicit set of sequence keys within one
entity and one economic tick. It rejects missing and repeated keys,
empty sides and attempts to subdivide an already protected surface.
Selection follows authorization and vintage resolution. A later
correction of a withheld quote remains withheld. The two sides share
the same input fingerprint, market, units and canonical list of
withheld keys. They have distinct sample purposes.

`Surface::compare` tries three declared starts per pricing law, ranks
successful starts by training loss, resolves ties by declaration order
and freezes every choice before scoring validation quotes. Users can
replace the starts, bounds and work limits in `Design::european`.
Each start retains its diagnostics or failure. A family without a
successful fit has no fitted price, no validation residuals and no
substitute parameters. Cancellation aborts the comparison. A validation
error divided by the half spread measures quote disagreement. It is not
a statistical z score. A fixed-chain test perturbs only withheld prices
and verifies identical selected parameters and predictions for all
three laws alongside changed residuals.

### Short-rate sensitivity of a European price

`Experiment::prepare_with_rates` changes the alternative's discounting
under the cash numeraire. The equity innovation, event and short-rate
innovation are independent within each law. The common coupling only
shares equity and event draws between worlds. Give the worlds identical
equity laws to isolate interest-rate risk.

Let the short rate follow the initial instantaneous forward rate plus
`η²t²/2 + ηW(t)`. Time uses elapsed 365-day years. At expiry T the
integrated Gaussian shock has variance `v² = η²T³/3`. The random
discount factor is the observed bond price times `exp(-vZ - v²/2)`.
Its expectation is the observed bond price, even at nonzero η.
The discounted equity price cancels the money-market accumulation.
Only the discounted strike changes. The independent lognormal ratio
therefore adds v² to each branch's log variance for the analytic
control. Integrating fixed-rate prices over Z independently checks this
calculation. This terminal control needs no time stepping. It cannot
answer questions about intervening barrier hits or correlated drivers.

An 88-byte checkpoint stores the next pair index, three pairs of
binary64 online moments and a SHA-256 seal over the experiment,
rate volatility, application-supplied evidence digest and reduction.
Resume reconstructs the distributions and draw addresses. Trusted
checkpoint files only. A digest detects accidental changes and
incompatible plans and supplies no authentication.
