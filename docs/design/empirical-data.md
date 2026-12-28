# M10.6 · Empirical data and hybrid modelling

[Roadmap and delivery order](../roadmap.md#m106-empirical-data-and-hybrid-modelling) ·
[Implementation status](../implementation.md#milestones) ·
[Architecture](architecture.md) · [Axioms](axioms.md)

**Acceptance plan.** See the [M10.6l review](../reviews/m106.md)
for the verified workflows, negative controls and limits of each claim.
Use the [empirical reference](../language/empirical.md) for syntax and
the [North walkthrough](../../examples/north/README.md) for a runnable
study. Retain the [Parquet and CSV writers](datasets.md) and the
[M8 adapter](research.md#discovery-and-empirical-testing) as regression
controls.

The central question is what information a particular participant could
use at a decision. A spot price can come from an observed quote, a model
of a market, or a calculation over eligible bids and asks. The experiment
chooses the source. The price keeps its instrument, currency, time,
provenance and visibility through every substitution.

## Language and reference cases

Read the [M10.6a decision record](empirical-language.md), including
[time and clocks](empirical-time.md) and [data and visibility](empirical-queries.md).
See [evaluation boundaries](empirical-queries.md#evaluation-boundaries)
and the [executable reference cases](../language/empirical.md).

**M10.6a.** Start with two hand-checkable studies. The first prices one
contract at a named instant with a revised quote. The second combines
observed rates, simulated underlying prices, published economic releases
and a derived spread throughout the same historical interval. Include
one incorrect program for each boundary in the studies.

Specify the following in a design draft with an EBNF overlay, examples,
binding and evaluation rules, semantic IR mapping, diagnostic cases and
round-trip tests. Promote each construct into the language reference and
conformance suite with its implementation.

| Concept | Required decision |
| --- | --- |
| Dataset declaration | Named reusable, importable schema. Give columns typed identities, units, precision, nullability and key roles. Distinguish an instrument identifier from a quantity of that instrument. |
| Source binding | An experiment or reusable scenario binds a logical name to a provider, snapshot and schema. Allow matching names, inline overrides and reusable mappings. Pin the resolved contents independently of location. |
| Observation | A typed selection supplies an existing `obs` port at a decision. Specify cardinality, time basis, observer and missing-value policy. Keep fixed parameters, observed inputs and random drivers distinct. |
| Derived data | Use [`dataset<T>`](empirical-queries.md#structural-dataset-types) to describe derived observations by payload. Check temporal requirements against the actual schema. Preserve availability and source identities for both successful and excluded rows. |
| Research workflow | Name samples, estimates, calibrations, path ensembles, predictions and evaluations. Define signatures, result types, failure states, dependencies and permissible reuse. Reject cycles and test-set feedback. |

Use `dataset` for schemas, `data` for physical sources, `mapping` and
`via` for external representations, `bind` for model observations and
[`sample`](empirical-queries.md#explicit-research-samples) for explicit research selections.
Evaluate `estimate`, `calibrate`, `simulate` and `validate` as candidate
spellings. Check whether ordinary functions,
named bindings and existing study constructs express the same operation
before reserving a keyword. Keep the workflow declarative. Reordering
independent declarations must preserve results. Write the model, study
and hypothesis in independent modules.

Use the [four diagnostic outcomes](language.md#diagnostic-outcomes).

- Reject a currency mismatch, an inaccessible column or a statically
  impossible information requirement at compilation.
- Stop a dependent activation before commit when supplied data violates
  its contract. Show both the binding site and the permitted source context.
- Warn when a legal policy produces evidence of a likely mistake, for
  example a declared freshness limit close to expiring across most rows.
- Leave a generalisation claim open when independence cannot be established.
  A mandatory condition for execution still has to hold.

## Typed snapshots and bindings

**M10.6b.** Deliver an in-memory provider first. Bind one quote to a
written model and the equivalent Rust-built model. Compare a hand-computed
payoff and the exact selected row. Extend the existing symbols, semantic
domains and passes under [AR08](architecture.md#empirical-data-and-hybrid-modelling).

1. Represent declarations, keys, bindings, query expressions and study
   dependencies by identity. Resolve names in the binder. Check types,
   units, dimensional relationships and access in their owning passes.
2. Resolve a source relative to its study or explicit root. Pin provider
   and schema versions, partition inventory, immutable content identity,
   mapping, vintage, time conventions, permissions and transformation
   revisions. A path alone cannot identify a snapshot. Recheck authority
   on access and restart. Keep credentials outside reproducible artefacts.
3. Validate available metadata before execution. Validate each decoded
   batch before exposing it. Check exact decimal scaling, timestamps,
   entity and instrument mappings, key uniqueness and numeric domains.
   Require explicit conversions for rounding or precision loss. Distinguish
   null, invalid numeric data, absent rows and withheld values.
4. Lower a validated selection to typed column indices and temporal
   operations. Share immutable plans, snapshots and eligible indexes.
   Keep run cursors, windows, scratch and pending publications private.
   Key caches by the actual dependencies and visibility scope. Test an
   unrelated edit, a changed mapping and a replaced file at the same path.

## Readers and query plans

**M10.6c.** Implement the same reader contract for the following inputs.

| Source | Required controls |
| --- | --- |
| Parquet | Default file format. Project required columns including keys. Push safe filters into the reader and skip row groups only when metadata proves exclusion. Recheck residual predicates. Test absent statistics, decimal scales, timestamp units, nulls and partition boundaries. |
| CSV | Explicit mapping, encoding, delimiter, quoting, decimal and time conventions and null markers. Reject malformed or ambiguous values with row and field context. Match the typed Parquet control. |
| Memory and extensions | Supply typed batches from Rust. Exercise a snapshot-only database test provider and a forward-only feed test provider. Declare projection, ordering, seek, replay, consistency and cancellation capabilities. Reject unsupported guarantees before execution. |

Define the boundary for database and live-feed implementations here.
The acceptance providers exercise snapshot transactions, delayed events,
disconnect, retry, duplicate delivery and replay from a captured log.
Production vendor connectors can use that contract independently.

Plan lazy scans and reusable bounded batches. Account for decoder buffers,
dictionaries, row groups and indexes, including oversized values. Use
ordered cursors for monotone reads and time/entity indexes for random
access. Require a bounded sort or explicit preparation error for disorder.
Test query equivalence with pushdown disabled, varying file order and
batch sizes. A filter must preserve competing revisions and as-of choices.

Compare Arrow-backed batches with existing [typed result batches](../../crates/millrace-results/src/lib.rs).
Measure copy and conversion costs, null representation, lifetimes and
dependency impact. Borrow compatible buffers where safe. Document any
required copy. Keep Arrow, Parquet and CSV details outside semantic IR,
the runtime scheduler and numerical kernels. Round-trip a Millrace result
table through an explicit input mapping and check it with an independent
reader. Preserve units and clock metadata alongside physical values.

## What a model can know

**M10.6d.** Generalise the [M8 information-time checks](research.md#reproduce-the-study).
Each observation has an entity, field, event or effective time, availability
to the observer, revision, value and origin. Define calendar, zone, tick
conversion and ordering at equal ticks, including batch order. Make a
same-time publication visible only after its authorised delivery.

For each decision first restrict by permission, requested economic time
and availability. Select the latest eligible revision per logical key.
Then apply the query's selection and aggregation rules. Reject ambiguous
ties. A row known today about a future scheduled dividend can be used as
an announcement. Its eventual payment remains a separate observation.

| Query | Test |
| --- | --- |
| Snapshot | Require an exact quote at the requested instant. Fail for a missing instrument. |
| Event stream | Preserve distinct trades with identical timestamps and stable sequence keys across restart. |
| As-of lookup | Find the latest eligible prior quote per instrument. Enforce maximum age across closures. |
| Window | Distinguish 30 trading sessions from 30 calendar days and 30 observations. Check endpoint inclusion. |
| Cross-section | Reconstruct the chain known at one cutoff across strikes and maturities. Exclude late quotes. |
| Panel | Track changing membership, listings and delistings. Detect joins across instruments and survivor selection. |

Use a January indicator first published at 2.3% on 14 February and revised
to 2.1% on 14 March. On 31 January no value is visible. On 20 February
the answer is 2.3%. After the March publication it is 2.1%. Repeat from
each snapshot, from a checkpoint and after changing only later rows.

Require declared policies for missing, stale, duplicate, irregular and
out-of-order data. Reject unresolved requirements by default. Allow
explicit exclusion, bounded carry-forward, resampling or interpolation
with recorded assumptions and counts. A derived value inherits the
latest required availability and the applicable restrictions of its
inputs. Interpolation using a later observation cannot enter an earlier
decision. Report retrospective reconstructions separately.

## Hybrid execution

**M10.6e.** Permit independent bindings per port, entity and interval.
Test a full historical replay, an observed prefix with simulated continuation,
and simultaneous observed and simulated inputs. Require explicit precedence
or reject overlaps. Diagnose gaps. Specify the boundary convention, last
admissible observation, initial state, history, driver coupling and first
simulated instant. Apply each event once, including at the boundary.

Feed observations through the existing [runtime and process contract](dynamics.md#processes-and-stochastic-contract).
A solver trial may read eligible observations without consuming input
irreversibly. Split at relevant publication boundaries. Preserve the same
driver realisation under retries and refinement. Exercise diffusion,
jump and Lévy processes and a history-dependent custom evolution.
Require the declared interpretation and method for each law.

Pin cursors, eligible revisions, buffered lookback, pending deliveries,
model and driver state and source identities at a committed checkpoint.
Restore before, at and after handoff. Compare exact committed histories
with uninterrupted runs. Swap one observed stream for a simulated one,
retain paired randomness where applicable and explain the first difference.
Record which external series remain fixed under intervention and which
can respond. Flag unsupported causal conclusions about frozen responses.

## Research samples

**M10.6f.** A sample is a reproducible selection over a pinned dataset.
The author declares named partitions with explicit, repeatable roles.
Enforce [information contracts](empirical-queries.md#information-contracts)
regardless of how the user implements a statistical procedure. Check
observation overlap, information flow and outcome horizons separately.
Record membership or a verifiable reconstruction, exclusions by reason,
observation and label horizons, as-of cutoffs, population, weights and
split rules. Give estimation history, calibration instruments, validation
data and the final holdout distinct roles. Allow shared information such
as today's spot where justified. Protect held-out targets and future
outcomes from fitting and selection.

- Implement chronological splits and rolling or expanding windows. Fit
  normalisation, imputations and other learned transforms inside the
  training fold. Account for label delays and remove overlapping outcome
  intervals where the design requires it.
- Reproduce the [credit study](research.md) and [Sundvik treasury warning](../../examples/sundvik/watch.mr)
  through the new input path. Compare vintages, sample counts, thresholds,
  forecasts, exclusions and counterexamples with the existing jobs.
- Change a future label, a late revision and a future constituent list.
  Earlier estimates, selected models and prices must be invariant.
  Deliberately leak each through an intermediate feature and require a
  located explanation. Reject final-test feedback into model selection
  for the declared independent test. A statically evident violation is
  a compiler error. Otherwise fail when the required evidence is available.

## Estimation

**M10.6g.** Extend the [numerical controls](research.md#numerical-controls)
to named estimation procedures over typed samples. Keep this workflow
independent of the decision on first-class estimation syntax. Start with moments,
regression and a likelihood fit for irregularly spaced log returns.
Specify return convention, dividends, split adjustments as known at the
cutoff, elapsed time basis, objective, units, bounds and sampling assumptions.
Support user-defined objectives through model and function evaluation.

Return typed estimates with the sample identity, parameter order, method
and version, convergence status, evaluations, residuals, constraints,
identification evidence and uncertainty under stated assumptions.
Record covariance or resampling results where justified. Preserve parameter
dependence when propagating uncertainty. Treat a failed fit as a result
that blocks dependent pricing unless an explicit alternative is selected.

Recover known parameters across seeded synthetic histories under
predeclared error and coverage criteria. Compare with a closed-form case
and an independent implementation. Test a constant predictor, collinear
parameters, insufficient history, invalid returns, boundary solutions,
an exhausted budget and cancellation. Reuse shared plans for refits.

## Calibration

**M10.6h.** Distinguish the historical probability measure used to model
realised outcomes from the pricing measure used to value claims. Declare
the pricing numeraire, curve conventions, risk premia or other links
between measures and the parameters shared or fitted separately. A
historical drift cannot silently supply a pricing drift.

Fit multiple constrained parameters to an eligible option surface at a
valuation cutoff. Define bid/ask treatment, currency, expiry calendar,
discounting, dividends, loss, weighting, admissibility, initialisation,
solver, stopping criteria and work limits. Record per-instrument residuals,
fit diagnostics, active bounds, sensitivity to starts and data, and
uncertainty. Pin any stochastic objective's draws and replication design.

Use a constant-volatility control, a stochastic-volatility model and a
jump alternative. Check independently generated prices, known-parameter
recovery where identifiable, a sparse chain with equally good fits,
inconsistent quotes and a failed solve. Demonstrate that similar residuals
can imply different out-of-sample values. Report that ambiguity.

## Simulation and validation

**M10.6i.** Condition paths on the information available at valuation.
Run the same payoff under alternate laws and fitted parameters. Couple
draws only under an explicit valid joint construction. Reuse shared
market history across paths. Stream payoff reductions and retain selected
trajectories under a declared evidence policy.

| Question | Required evidence |
| --- | --- |
| Does the method price the mathematical model correctly? | Check European calls and puts against an analytic diffusion control, parity under matching assumptions and an independent jump benchmark. Refine the time grid and path count separately. |
| Does the model fit unseen instruments? | Price withheld strikes or maturities at the same cutoff. Report errors against observable quotes and spreads, coverage, failed contracts and a simple benchmark. |
| Does it predict future outcomes? | Freeze predictions before label availability. Run walk-forward forecasts under the stated historical law, compare a baseline and score the untouched holdout. Respect temporal dependence and selection across trials. |
| Is the conclusion robust? | Separate numerical bias, Monte Carlo error, parameter uncertainty, input sensitivity and model disagreement. Report paired differences and uncertainty when justified. Preserve null results, an observed miss and an open claim. |

Keep a pricing-measure expectation distinct from a real-world forecast.
A single realised payoff cannot validate a conditional price. Apply the
[A14 requirements](axioms.md#a14-falsifiability) to any trading claim.

## Toolchain and exchange

**M10.6j.** Use the same validated study through Rust, CLI, host, language
server and visual authoring. Apply the existing diagnostic bags, localised
messages and [CLI conventions](cli.md). Show progress for preparation,
reading, fitting, simulation and scoring. Keep human reports concise.
Expose stable machine-readable results and bounded views for clients.

- Inspect schemas, units, keys, selected columns, query plans, sample
  counts, permissions and costs without executing a pricing job.
  Trace a price or exclusion through transforms, fit, chosen revisions
  and source sites. Redact restricted values, paths and derived evidence.
- Publish sample membership, estimates, covariance, residuals, path
  summaries, prices, forecasts, errors and counterexamples through the
  [result dataset contract](datasets.md). Link by stable identities.
  Check JSON/JSONL, CSV and Parquet agreement and cancellation safety.
- Package code, mappings, policies, provider versions, input fingerprints,
  sample definitions, methods, tolerances, driver identities and environment.
  Bundle redistributable snapshots. Resolve restricted inputs by verified
  local reference. Refuse missing, changed or unauthorised dependencies.
  A captured feed must replay without contacting its original provider.

## Reference project

**M10.6k.** Publish a multi-module asset-pricing example. Separate contracts,
schemas, market data transformations, process models, payoffs, experiments
and hypotheses. Keep data fixtures, Millrace sources and optional Python
preparation and independent verification in separate directories. Supply
a small redistributable, offline fixture with known answers, a reproducible
larger generator and a documented mapping for real quotes, option chains,
rates, dividends and corporate actions. Run a permitted historical sample
and record its provenance and redistribution limits separately from the
synthetic recovery study.

The tutorial must let a new researcher use the shipped CLI to do all of
the following without writing a glue program.

1. Check the project and inspect a quote before and after a correction.
2. Select an as-of date, estimate historical dynamics and calibrate the
   pricing models. Explain why a deliberately misspecified fit fails.
3. Value contracts under each model, compare held-out instruments and
   score a separate forecast. Inspect a counterexample and its evidence.
4. Replace the observed rate path with a simulated alternative. Compare
   it with the fixed-rate-path experiment and resume from a checkpoint.
5. Export the tables, reproduce the finding offline and locate an
   intentionally changed input. Repeat the small case with CSV and Parquet.

## Cost and replay

Apply [P01–P09](performance.md) at every step. Before optimisation set
numerical tolerances and resource limits for each workload. Compare
against an independent small reference, an unpruned read and the previous
release build on matched inputs. Report cold and warm compilation, editor
invalidation, preparation, decoding, index construction, execution, fitting,
export and teardown separately.

- Vary rows, selectivity, columns, entities, revisions, lookback, batch
  size, paths and workers independently. Include skew, a wide chain, late
  corrections and a slow consumer. Measure bytes read and decoded, row
  groups skipped, copies, allocations, CPU, throughput, tail latency,
  compiler memory, peak and retained runtime memory and restart cost.
- Include a 10 GB history shared by 100,000 Monte Carlo paths. Hold the
  selected window fixed while scaling paths. Verify that neither history
  storage nor decoding multiplies by path count. Account separately for
  shared snapshots, indexes, caches, per-worker buffers, active path
  state, mandatory evidence and output. Enforce admission limits before
  unbounded allocations and report any required spill.
- Compare serial and parallel evaluation, VM and supported native kernels,
  cache hits and misses, scan strategies, partitions, formats and restart.
  Require the declared replay guarantee. Compare logical values and
  decisions across encodings and keep distinct physical fingerprints.
  Identify the first differing read, draw, fit or decision on a mismatch.

## Qualification and review

**M10.6l.** Run the project from a clean environment with pinned inputs.
Cross-check numerical results and rejected cases independently. Inject
truncated files, schema drift, corrupted metadata, interrupted feeds,
revoked access, budget exhaustion, cancelled fits and failed publication.
Verify atomic results, bounded recovery and the absence of leaked
observations. Repeat the credit, Sundvik and stochastic process controls.

Review the architecture against [AR01–AR09](architecture.md),
[A01–A14](axioms.md) and [P01–P09](performance.md). Evaluate the quality
of the boundaries, guarantees and costs using counterexamples. Rank each
finding, assign ownership, fix it and rerun its acceptance check. Publish
the commands, measurements, limitations and review in the
[implementation log](../implementation.md#milestones). Carry the project,
negative cases and reproducibility bundle into M11 readiness and release
qualification.
