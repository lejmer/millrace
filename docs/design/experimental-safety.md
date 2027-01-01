# Experimental safety

**Required for Edition 1** · [A15](axioms.md#a15-experimental-safety) ·
[M10.9 delivery plan](../contributing/roadmap.md#m109-experimental-safety) ·
[Implementation status](../contributing/implementation.md#milestones)

A researcher must be able to ask **what would have to be wrong for this
conclusion to be invalid?** Millrace must show the relevant premises,
observations, interventions, methods, uncertainties and remaining
obligations. It must prevent a violation of the experimental design from
silently becoming a scientific finding.

This is the acceptance contract for M10.9. The implementation register
records which checks have passed. Every requirement below belongs to
Edition 1, including the interactions between the seven guarantees.

## The promise

| Boundary | What success establishes |
| --- | --- |
| Compilation | The selection is well formed, authorised and consistent with the facts established so far. All mandatory static proofs succeeded. Every remaining required check has a defined guard, enforcement point and failure action. |
| Preparation | The actual sources, vintages, permissions, providers, methods, budgets and prior study history match the validated selection. All obligations due before execution have passed. |
| Execution | Each committed result satisfies the applicable checks on its actual path. A check on one path establishes nothing about unvisited paths. |
| Scientific finding | The evidence supports this precise claim for the stated population, time, information set, intervention, premises and uncertainty. Any reliance on external facts remains visible. |
| Replay | An independent execution or verification meets the declared equivalence criterion and preserves the claim's conditions. |

An accepted result includes a value made available for use by a later
computation, a committed effect and a finding published through any API.
Provisional solver iterates, previews, traces of rejected work and partial
searches have distinct status. They may explain a failure but cannot enter
another study as successful results. Publication includes file export,
streaming, cached answers, generated hypotheses and editor actions.

A sound experiment can reject its own hypothesis. It can also describe
the world poorly. The guarantee covers the declared model, the recorded
inputs and the specified evidence rules. The truth of an external statement
such as “this vendor recorded first publication correctly” has to come
from outside the language. Make that boundary inspectable.

### A running example

In the [inventory study](../../examples/tour/inventory.mr), Monday demand
is initially 13. A correction to 16 is published after the order decision.
Opening stock is 20, a replenishment adds 10 and Tuesday demand is 12.

| Monday information | Remaining | Threshold 5 | Threshold 8 | Tuesday missed sales, baseline / alternative |
| --- | ---: | --- | --- | --- |
| Original report of 13 | 7 | Wait | Order | 5 / 0 |
| Later correction to 16 | 4 | Order | Order | 0 / 0 |

Both calculations are arithmetically correct. Only the first answers the
question about Monday's decision. A retrospective calculation may use the
second row when explicitly posed that way. Replacing the order rule,
precomputing a feature, replaying an export or calling a library must
never turn the second row into admissible evidence for the first question.

Now choose the threshold after inspecting Tuesday's outcome. The calculation
still describes those two days. The same days cannot serve as untouched
confirmation of the selected rule. This distinction must survive saving
the threshold as a constant and starting a new process with the same
recorded study history.

## Audit and scope

M10.9a begins with a whole-system review. Build a versioned coverage matrix
in the repository. Give each rule and adversarial case a stable identity.
For each rule record the normative source, owner, enforcing pass, applicable
entry points, prohibited outcome, legal control, evidence required, current
behaviour, reproducer, fix revision, cost probe and independent retest.
Distinguish a missing check, a check lost at a boundary, a false rejection,
a misleading result and an unmeasured cost. Rank findings by consequence
and repair every finding.

Start with these concrete questions.

1. What can each author express in text, Rust, the visual editor, the
   standard library, a generated program or an external operation? Follow
   the same selection through headless studies, the CLI, host and clients.
2. Which required facts are established, retained dynamically or supplied
   by trust? Locate every decision that currently relies on a convention,
   caller discipline, undocumented default or unverified declaration.
3. Where can a dependency disappear? Examine defaults, aliases, higher-order
   calls, loops, conditional reads, model projections, substitutions,
   interpretations, data adapters, optimisation, checkpointing and exports.
4. Which invalid studies currently run, which valid studies fail, and
   which incomplete computations can still produce persuasive reports?
   Record the smallest reproducer and a realistic project for each family.
5. What can be resolved once per revision or binding? Measure checks that
   scale with rows, agents, paths, trials and evidence volume. Identify
   the irreducible runtime work and the trusted boundary of every method.

Use [M10.6](../reviews/m106.md), [M10.7](../reviews/m107.md) and
[M10.8](../reviews/m108.md) as starting evidence. In particular,
[E3](../language/empirical.md#e3-research-samples) window checks alone
cannot establish that preprocessing, labels and model selection respected
the split. Test the entire path. Cover third-party implementations of
each extension contract on the same terms as the bundled implementation.

### Enforcement and failure

Preserve [S4 and S5](../language/README.md#s4-compilation-and-execution-contract)
and [F5](../language/functions.md#f5-discharge-and-enforcement). Keep
language validity, execution success and scientific outcomes separate.

| Situation | Required action |
| --- | --- |
| Illegal access, ill-typed use, inconsistent mandatory background, established active violation or missing mandatory static proof | Reject the affected selection at compile time. Point to the use and relevant supporting declarations. |
| A check depends on permitted later inputs | Carry the exact applicability guard. Check at the earliest valid binding, preparation, activation or publication boundary before relying on the result. |
| Active executable requirement fails, lacks required input or cannot be evaluated | Stop dependent work with a located error. Preserve the previous committed state. Never turn failure into a dropped observation, false predicate or fresh draw. |
| Optional proof or evidence search cannot settle the question | Retain an open obligation and any established facts. Withhold the unsupported conclusion. |
| A concern cannot affect validity under the declared contract | Report a warning. A warning cannot discharge a requirement. |
| A valid case falsifies the expectation | Publish the negative finding and its witness within the reader's permissions. |

Keep unconditional checks of structure, types and authority even on
dormant paths. Do not execute an inactive guarded predicate. An unknown
guard supplies no unconditional proof. A possible future failure can be
handled dynamically only when the rule permits it. A finite budget never
licenses weaker requirements. A failed trial stays in the study record
even when an independently specified recovery method succeeds.

## Compiler and runtime

M10.9b extends the [existing compiler boundaries](architecture.md).
One semantic definition must have the same meaning in every frontend.
Preserve separate identities for the definition, each consuming use,
the model instance, the experiment arm and the concrete activation.

| Owner | Required work |
| --- | --- |
| Model, Expression and Assumption IR, symbols | Represent authored identities, dependencies, permissions, requirements, policies and evidence requests. Preserve source, imported and generated origins. |
| Dependency analysis, control flow, type checker, assumption resolver and solvers | Compute revisioned facts, applicability and proof dependencies. Check permissions, dimensions, consistency, control dependence and information flow. |
| Compilation, lowering and plan analysis | Select the required subgraph. Carry residual checks, evidence requests and source mappings into an immutable plan. Check every transformation against the same obligations. |
| Numerical and stochastic services, VM and native kernels | Return values, failure identity and required numerical evidence under the selected method contract. Keep draws and economic commits under runtime control. |
| Runtime, accounting and storage | Enforce dynamic access, timing, shared snapshots, atomic effects, history retention and restore. Preserve failed attempts separately from committed state. |
| Studies, experiments and hypotheses | Own partition and exposure history, design comparisons, method admission, search coverage, evidence checking and the permitted conclusion. |
| Results, exporters, protocol, host, CLI and editors | Project the same authorised evidence and diagnostics. Presentation has no authority to make a scientific decision. |

### Facts and obligations

Use immutable query results beside the semantic IR. Key a fact by its
definition and use, selected roots, bindings, observer, decision time,
population, partition, intervention, method and supporting revisions where
these affect the answer. Share common facts. Retain the derivation edges
needed to explain each fact and to invalidate it independently.

Each obligation records a stable rule and use ID, subject, condition,
guard, scope, dependencies, required evidence, enforcement phase and
failure consequence. Record the proof and its supporting facts, the
remaining executable check, the specific external attestation or the
unresolved question. A proof of one conjunct leaves the others active.

1. Resolve types, identity and authority before evaluating data. Compute
   summaries for functions, methods, callbacks, views, fitted artefacts,
   model selections and external calls. Keep field, component and output
   dependencies separate. For recursion or loops compute a sound fixed
   point or a conservative bound. Never infer absence from an incomplete
   traversal.
2. Propagate both value and control dependencies. A conditional result
   depends on the decision and the selected arm. Retain guarded alternatives
   when selection is dynamic. Distinguish inputs that could matter from
   those actually read. An unreachable sibling must not force its data.
3. Discharge checks using independent facts. Reuse a proof only where the
   new context implies its applicability and preserves its assumptions.
   Carry a compact reference to each justification across lowering. Reject
   an optimisation that changes observability, the first failure, numerical
   guarantees, draw identity or admissible evidence.
4. Prepare dense check schedules at the relevant boundaries. Evaluate each
   guard on its specified snapshot. Validate effects and postconditions
   against the simultaneous proposal before publication. Retain the
   evidence needed to explain a veto without exposing private state.
5. Invalidate transitively on changed data, membership, methodology,
   permissions, trusted premises or prior exposure. Identical numerical
   values do not imply interchangeable evidence. Test warm incremental
   queries against a cold rebuild after each edit.

For example, fitting volatility on all of 2025 and multiplying by an
exposure yields a risk estimate that still depends on the fit, its training
rows and their publication times. Inlining the multiply, binding the fit as
a parameter, serialising it or projecting only the risk output must preserve
that history. A decision in June 2025 cannot consume it.

### Language and diagnostics

Use existing declarations, types, contracts, `premise`, study bindings and
metadata wherever they express the rule. Keep trust distinct from a
Boolean expression or a provenance category. For every new authored fact
deliver its Edition 1 specification, EBNF, source emission, Rust builder,
visual and generated forms, library interface and conformance fixtures
with the enforcing step. A host-only switch cannot satisfy an authoring
requirement. Every existing safety obligation applies by default.

Use stable diagnostic codes, typed arguments and localised messages.
Show the first invalid use, the required fact, the conflicting fact or
missing evidence and the shortest relevant dependency path. Include
observer, cutoff, partition, arm and method where relevant. Offer related
locations for the origin, guard and prior disclosure. Present the same
decision in the CLI, JSON, editor and host. Redact unauthorised values,
source identities and existence information, including in error paths.

## ES01. Information safety

**M10.9c.** At each decision, restrict all influences to the information
legitimately available to that observer at that instant for that purpose.
Apply [A06](axioms.md#a06-information-locality) and the
[information clauses](../language/empirical.md#e4-study-information-clauses)
to the complete computation.

- Preserve event time, first publication, revision, receipt, permitted
  observer, effective interval, vintage, sequence and decision batch.
  Apply the relevant delivery and same-time ordering rules. A corrected
  value cannot retroactively replace an earlier decision input.
- Trace selection as well as payloads. Include filter predicates, branch
  guards, existence and absence, join keys, row counts, order, windows,
  membership, grouping, interpolation, imputation and stopping decisions.
  An old price selected by inspecting a future window can leak the future.
- Preserve the original information sets through aliases, reshaping,
  aggregation, resampling, fitted transformations, calibration, residuals,
  generated features, hyperparameters and imported model artefacts.
  Include the vintage of the eligible universe to expose survivorship bias.
- Keep simulator state, participant observations, research labels and
  debugging authority separate. A role cannot learn a pending settlement
  from an audit channel. A label may mature after the prediction cutoff
  but can enter evaluation only after publication and never feed that
  prediction.
- Check every provider at preparation and each time-dependent read at its
  actual cutoff. A source with unknown availability cannot justify a
  point-in-time claim. A retrospective study can use a later vintage
  when its declared question permits that information.

For a fixed model, observer, decision, declared inputs and addressed
innovations, two histories indistinguishable to that observer must give
the same authorised decisions and visible effects up to that cut. Include
observable control outcomes and model-visible failures. Compare paired
histories with future revisions, hidden holdings and later membership
altered independently. Do not compare outcomes after a legitimate new
delivery as if the histories were still indistinguishable.

## ES02. Assumption safety

**M10.9d.** Extend the [assumption catalogue](assumptions.md) and
[contract rules](../language/functions.md#f3-premise-declarations).
Bind each premise to the relevant instances, population, regime, time
interval, observer, data vintage, experiment arm and method. Record its
origin, revision, rationale and consumers. Distinguish requirements,
hypotheses under test, optional candidate restrictions, definitions and
externally asserted facts.

Prove applicability first. Check joint consistency, definedness and
satisfaction under independent evidence. Prevent self-justification,
cycles through derived results and reuse outside the proved scope.
A passed precondition may justify a subsequent check within its guard.
An expectation cannot justify itself. Resolve conflicts before inference.
Recheck at regime changes, substitutions, policy boundaries and restore.
A premise established in a liquid market does not transfer to a halted one.

### Trust boundary

Represent an externally asserted fact as an explicit attestation attached
to a specific premise use in the study catalogue. Keep the model's
requirement and the evidence offered by the experiment separate. Include
the proposition, accountable source, rationale, supporting reference,
revision, relevant scope, effective dates and review or withdrawal history.
Expose it to the researcher before reliance and attach it transitively to
every dependent result, including library and generated results.

| External fact | Checks Millrace still owes |
| --- | --- |
| The vendor's timestamp means first public release | Validate schema, revision ordering, snapshot identity, cutoff, permissions and actual use. |
| A proxy measures the intended construct or an instrument is exogenous | Preserve the identification assumptions, population, interventions and available tests. Keep the conclusion conditional. |
| Observations satisfy a distributional or dependence assumption | Check the sampling design, known overlap, diagnostics and applicability of the method. Report contradictory evidence. |
| A provider implements a declared operation | Pin implementation, signature, effects, information sources, numerical guarantees and conformance evidence. Restrict its inputs and results to that contract. |

Trust is available only for facts outside mechanical verification. It
cannot suppress a known violation, manufacture a mandatory proof, expand
permissions, erase a recorded disclosure or turn a failed method into a
success. No blanket trust flag. Require a new revision for changed meaning.
On withdrawal, mark dependent evidence as relying on the withdrawn fact,
invalidate current reuse and preserve the original historical record.

Imports must distinguish verified Millrace lineage from a documented
external assertion and from missing history. Uninstrumented preprocessing,
earlier human inspection and unrelated executions outside the recorded
history are external facts. Require disclosure for claims relying on
them. Missing evidence cannot silently become an assertion of independence.

## ES03. Experimental isolation

The dynamic kernel contract separates compiled revision from provider
configuration. The latter identifies private fixed inputs and initial
state and excludes reusable scratch. Paired arms require identical
configuration across bindings and migrations. Custom process and renewal
providers identify their implementation and fixed parameters. Checkpoints
bind only selected providers, in plan order. A dishonest provider that
misstates its configuration violates the external trust contract.

**M10.9e.** Freeze a comparison design before executing the arms. Record
the population, estimand (the quantity being compared), intervention
targets, baseline bindings, initial state, shared and independent inputs,
observation rights, timing, outcome definitions, sample design, numerical
policy, stopping rule and any allowed differences.

1. Resolve the effective design of each arm, including defaults, provider
   configuration, nested instances and inherited premises. Compare by
   identity and meaning. Reject an undeclared change even if the two
   current values happen to agree. Identify every declared joint change.
2. Apply [substitution rules](../language/deployments.md#d5-policy-arms)
   to the exact selected uses. Verify units, direction, timing, permissions,
   state migration, pending claims, contracts and shared driver bindings.
   Preserve unaffected siblings. A strategy replacement cannot quietly gain
   a faster feed, lower fees or different settlement priority.
3. Match exogenous shocks by source, component, scope, occurrence, member
   and replicate. Preserve the declared coupling under branch changes,
   worker reordering and additional draws. A common seed is insufficient.
   Reject a paired estimate when the requested pairing cannot be justified.
4. Recompute endogenous consequences independently from each arm's own
   committed state. Shared initial conditions need not produce identical
   later populations, event counts or prices. Account for attrition and
   missing pairs under the declared estimand. Never condition a comparison
   on post-intervention survival without making that target explicit.
5. Apply [batch semantics](execution.md) and A04 to every arm. Validate
   units, balances, ownership, permissions, settlement and simultaneous
   postconditions. A veto publishes no partial effect, advances no draw
   stream and supplies no successful outcome. Compare only complete,
   eligible arms and report failures and exclusions.

Run [Sundvik](../../examples/sundvik/README.md) with the reserve rule
changed for operators alone. Check unaffected roles, paired innovations,
ledger reconciliation and the first downstream divergence. Repeat with
an undeclared information change and a veto at a settlement boundary.

## ES04. Statistical validity

**M10.9f.** A statistical conclusion must name its population, sampling
unit, estimand, design, estimator or test, assumptions, uncertainty
procedure, selection process and scope of generalisation. Make each
method declare the conditions required for its guarantee. An author
can explore a dataset without requesting confirmatory evidence.

### Membership and dependence

- Extend E3 across providers, renamed or derived datasets and persisted
  artefacts. Track original entity and observation keys, feature windows,
  outcome intervals, publication cutoffs and group memberships. Preserve
  duplicate and revised identities. Detect a split evaded by copying rows.
- Separate fitting, validation, discovery and holdout use. Include
  normalisation, imputation, dimensionality reduction, universe selection,
  feature choice, calibration, early stopping and hyperparameter search.
  Fit transformations within each training fold and freeze them before
  evaluation. Verify the truncation and actual membership of every fold.
- Compute effective information and label horizons. Check overlap across
  roles, rolling windows, panels, repeated subjects and shared shocks.
  Apply the declared grouping, purging, gaps and embargoes. Reused history
  can be valid in a walk-forward design. Require each training outcome
  to have matured and become available at that fit. Preserve the distinct
  rules for frozen holdouts.
- Distinguish observations, independent units, clusters, blocks, paths
  and paired replicas. Reject a known violation of the selected method.
  Require dependence-aware uncertainty for correlated data and evidence
  for remaining independence assumptions. A thousand agents sharing one
  economy-wide shock do not supply a thousand independent shock histories.
- Record missingness, censoring, weights, eligibility, exclusions and
  failed trials. Verify denominators and effective sample sizes. Prevent
  silent survivor selection, dropping failed fits and post-hoc changes
  of the measured outcome.

### Search, disclosure and reuse

Freeze a confirmatory protocol before it can see protected outcomes.
Record candidate families, endpoints, direction, baselines, metrics,
selection and tie rules, stopping conditions, planned looks, uncertainty
targets, adjustment method and allocation of error across tests. Include
human-directed and generated alternatives. Keep negative outcomes,
abandoned trials, interim metrics and selection decisions in the history.

Maintain a durable record of exposure by underlying observations, study
lineage, population, purpose, recipient and protocol. A score, selected
winner, plot, diagnostic or generated suggestion can disclose information
even when raw rows remain hidden. Reserve access atomically before
disclosure. Record what was revealed and to whom. A crash with uncertain
delivery counts as potential exposure. Concurrent clients cannot both take
a first look. Retries with the same identity reproduce the original
disclosure. They cannot mint another independent test.

Track reuse across commands, forks, caches, exports, resumed checkpoints
and host sessions. Join inherited histories on import. Renaming a file,
rewinding a run or copying a study cannot restore holdout status. A
checkpoint can restore computation but cannot undo what a researcher
learned. Reconstruct outside history under the ES02 trust boundary.
When independent provenance cannot be established, withhold the fresh
holdout claim.

Implement and qualify fixed designs, multiple comparisons, nested model
selection, blocked and grouped validation, walk-forward fitting and
sequential or adaptive designs. Each must specify a valid error criterion
and its prerequisites. Check family coverage, dependence assumptions,
stopping and previous looks. Reproduce adjusted decisions with independent
controls. Selection among 10,000 candidates cannot inherit an unadjusted
single-test guarantee. A prospectively frozen winner tested once on an
independent untouched sample is a different design. Preserve that legal
case. An adaptive protocol must justify its reuse under the declared
method. Otherwise retain exploratory findings and require new admissible
evidence for confirmation.

## ES05. Numerical safety

The scalar kernel enclosure evaluator carries deterministic intervals,
including comparisons and lazy guards. It refuses to certify an
ambiguous guarded path or an operation without a rounding guarantee.
Finite-law comparison enumerates the joint support of the selected
outputs at fixed inputs and checks every mass exactly. Pricing tables
report sampled minus analytic values on each side and for the paired
contrast. An analytic control compared with itself has no residual.
These diagnostics cannot certify equality of continuous laws.

**M10.9g.** Apply [numerical contracts](../language/numerics.md),
[linear system semantics](../language/solve.md) and
[stochastic dynamics](dynamics.md) to downstream decisions as well as
individual calls. Specify a method contract for every built-in, library
and external numerical path, including every accelerated implementation.

| Operation | Evidence required before accepting the requested result |
| --- | --- |
| Arithmetic, units and representation | Domain, range, conversion, precision, rounding and exact scheduler representability. Reject nonfinite or overflowing values where forbidden. |
| Linear algebra | Scaling, rank criterion, conditioning, residuals, solution class and the applicable uniqueness, least-squares or minimum-norm conditions. |
| Optimisation, fitting and calibration | Feasibility, termination reason, objective and residuals, derivative checks where required, constraints and identification evidence. Distinguish a feasible iterate, local optimum, global bound and identified estimate. |
| Integration, transforms and time evolution | Domain, tail treatment, grid, interpolation, event location, convergence and discretisation evidence at the requested tolerance. |
| Stochastic processes | Driver, law, time change, jump and dependence assumptions, calculus and method compatibility. Check discontinuous clocks and non-Gaussian increments. Never infer Itô semantics from the presence of an SDE. |
| Sampling, enumeration and interpretation | Joint draw identities, probability mass, coverage, sampling uncertainty and provenance of the interpretation. Exact enumeration needs complete support and exact arithmetic. Separate an authored law correspondence from an established identity. |

Keep exact values, guaranteed enclosures, convergence estimates, sampling
intervals, parameter uncertainty and model discrepancy distinct. Propagate
the relevant evidence through functions, compositions, fitted parameters,
comparisons, economic thresholds and published conclusions. Preserve units,
dependence, confidence levels and error budgets. Reusing the same random
variable or numerical approximation twice does not make the errors
independent. If a method cannot supply the needed bound, retain a weaker
explicit result or withhold the claim.

For a required positive margin, an enclosure from −0.01 to +0.03 cannot
establish the sign even if the point estimate is positive. Refine within
the pinned method and budget. If still unresolved, block an effect requiring
a certified sign or leave the scientific question open. A declared rule
that acts on a rounded quote can still execute using its specified rounding.
It makes a different claim. A confidence interval cannot replace a
deterministic enclosure.

Check [interpretations](interpretations.md) against the original selected
graph, including shared variables, guards and domain restrictions. An
analytic price and a sample mean agreeing within tolerance support the
tested comparison. They cannot establish equality of the laws. Keep
the analytical, numerical and simulation evidence separately inspectable.
Prohibit silent solver changes, discarded failed paths, unreported
regularisation and unqualified precision gained through display rounding.

## ES06. Evidential soundness

Study reports, research reports and prediction scores expose read-only
evidence. A streaming client can consume a study to take ownership of
its rows and cursor. Detached rows cannot construct a checked report.
Prediction manifests can declare an `equivalence_margin` strictly between
zero and one in absolute error-rate units. Spend half the family alpha
on each tail at every planned look. Require the entire simultaneous
gain interval strictly inside the symmetric margin. A false result means
insufficient evidence. A missing result means no applicable bound or no
declared margin. This comparison concerns expected predictive loss against
the training baseline. It grants no causal, structural or law equivalence.

**M10.9h.** Treat a finding as a typed claim with a verifiable evidence
record. Include its proposition, quantifier, population, eligible and
excluded cases, information boundary, time horizon, intervention, method,
scope of successful evaluation, supporting premises, uncertainty, search
coverage, counterevidence and unresolved obligations. Preserve the
difference between a premise used in one derivation and a premise shown
to be necessary.

| Evidence | Permitted claim | What still needs support |
| --- | --- | --- |
| One valid execution | This outcome was realised under these conditions | Frequency, necessity or external validity |
| One admissible counterexample | This universal claim is false | The opposite universal claim |
| Complete proof over a nonempty domain | Entailment within that domain, with the recorded premises | Extension to other populations or contexts |
| Valid witnesses on both sides | Contingency | A probability of either outcome |
| Empty population | No admissible case | Any substantive inference |
| Interrupted or incomplete search | Established witnesses, partial coverage and open questions | Exhaustion, absence or optimality |
| An estimate or test | The stated method-specific result with its uncertainty and assumptions | Exact equality, truth by non-rejection, generalisation beyond the design |
| Simulation intervention | A model-relative response to the declared intervention | A causal effect in the observed world |
| Observed association or held-out prediction | Association or predictive performance under the tested design | Mechanism, identification, profitability or causal effect |

Apply [R5–R7](../language/studies.md#r5-domain-of-a-conclusion) independently
of search order. Check witnesses against the original semantic selection,
including guards, definedness, eligibility and trust scope. Verify proof
steps and exclusion coverage independently of the search that proposed
them. A proposed hypothesis, optimizer suggestion or generated proxy
cannot validate itself. Report impossible required premises as errors,
empty eligible populations separately and remaining undecided regions
explicitly. A valid refutation can settle a universal before search ends.

For empirical causal claims require an explicit identification argument,
target population, intervention, comparison, measurement and selection
assumptions, applicable diagnostics and sensitivity analysis. Record
external assumptions such as absence of unmeasured confounding. An
identified result remains conditional on that argument. Without it,
preserve only the supported association, prediction or simulation claim.
For a tradable effect additionally require a benchmark, executable timing,
fees, market impact, risk and search-aware validation.

A downstream operation that strengthens a conclusion or widens its domain
creates new obligations. Recheck them at the use. Preserve qualification
when aggregating, formatting, exporting, reimporting, generating code or
presenting a result visually. A client cannot relabel a provisional value
as verified by dropping a column.

## ES07. Reproducibility

**M10.9i.** Use the [restore](restore.md), [results](results.md) and
[dataset](datasets.md) contracts. Seal a reproducible bundle for every
accepted finding, including a negative result. Retain the following
information directly or through immutable, verified, retrievable references.

- Source and generated programs, semantic identities, library and toolchain
  revisions, selected outputs, bindings, contracts, accepted premises,
  external attestations and their status at the time of the decision.
- Original source identities and vintages, mappings, publication and
  membership history, data capture, authorisations, preprocessing, fit
  artefacts, partitions, exclusions, exposure history and frozen protocol.
- Initial state, interventions, effective differences, pending work,
  calendar and clock rules, addressed innovations, coupling, random
  generator, numerical methods, solver settings, limits, worker and
  backend environment, provider revisions and external responses.
- Results, claim scope, proof and witness references, uncertainty,
  diagnostics, rejected attempts, search history, stopping reason and the
  declared replay criterion. Include enough information to locate the
  first divergent dependency, decision or commit.

Choose the replay criterion before execution. Exact replay compares
ordered events, decisions and values under the pinned environment.
Numerical replay checks specified quantities, units, norms and tolerances.
Distributional replay checks prespecified observables, replication design,
test, error criterion and decision rule. Report inconclusive tests as
such. No tolerance authorises changed permissions, premise scope,
accounting, experiment membership or a stronger scientific claim.

Verify all required resources before reuse. A missing vintage, altered
attachment, incompatible provider or lost disclosure history blocks the
dependent certification. A data licence may require a restricted archive.
Preserve an authorised verification path and state which parts an
unprivileged recipient cannot independently reproduce. A digest alone
cannot reconstruct unavailable data.

Resume must preserve the evidence already collected, outstanding checks,
search and random coordinates, pending effects and run identity. Reconcile
the current disclosure history before allowing another protected read.
Cancellation, evidence storage failure and retry cannot lead to duplicate
disclosure rights, an unrecorded finding or partial publication.

## Adversarial conformance

**M10.9j.** Maintain executable, versioned studies with independent expected
answers. For each pair change one fact and verify that the consequence
changes for the intended reason. Include syntactically valid, numerically
plausible violations. Check the actual code, severity, primary span,
related dependency path, publication boundary and surviving independent
results. A parser error or unrelated rejection cannot pass a safety test.

| ID | Adversarial change | Expected outcome and positive control |
| --- | --- | --- |
| ES01-A | Replace Monday's report with a later revision, including through an alias or as-of join | Reject the forecast use. Accept the original 5 versus 0 missed sales and the separately labelled retrospective calculation. |
| ES01-B | Read privileged state through a branch, row count, missing value, cached fit or imported normalisation | Reject or stop before use. Vary hidden data without changing legal decisions. Confirm the result can change after authorised delivery. |
| ES02-A | Move a proven premise to another population, time, regime or observer | Require fresh evidence. Keep the original result valid in its scope. |
| ES02-B | Introduce a circular premise, inconsistent requirements, expired trust or an active dynamic failure | Reject at the appropriate boundary. Check an inactive branch stays dormant and a conditional result retains its valid premises. |
| ES03-A | Change only one operator policy, then also change its feed latency or trading costs | Accept the isolated change, reject the concealed change and accept an explicitly joint intervention with different attribution. |
| ES03-B | Add an unused draw, permute workers, break a pairing or veto the last proposal | Preserve matching coordinates, detect invalid pairing and verify rollback against the prior checkpoint. |
| ES04-A | Fit a scaler before splitting, overlap a target horizon, copy a subject across folds or count shared shocks as independent | Detect the specific design violation. Reproduce training-only fitting and admissible blocked validation. |
| ES04-B | Select a winner on holdout, fork after viewing its score, make simultaneous first requests or stop early on significance | Prevent a fresh single-test claim. Reproduce a prespecified independent test, adjusted family and valid sequential procedure. |
| ES05-A | Supply rank deficiency, a failed calibration, underresolved jumps or a bound crossing the decision threshold | Reject the stronger result. Check minimum-norm, correctly qualified fit, refined grid and certified sign controls. |
| ES05-B | Substitute independent shocks for a shared one or pair an interpretation with a different sampler | Detect changed covariance or missing correspondence. Reproduce the [shared spread variance of 4 and independent variance of 34](../reviews/m108.md#scientific-controls). |
| ES06-A | Empty a population, exhaust the proof budget or hide a failing case | Distinguish emptiness, unknown, evaluation failure and refutation. Check a complete proof and a replayable witness. |
| ES06-B | Promote a simulation to empirical causality, an exploratory fit to confirmation or non-rejection to equivalence | Refuse the promotion. Preserve the narrower finding and test a justified equivalence claim with declared tolerance. |
| ES07-A | Change a vintage, provider, method tolerance, trust revision or cached dependency without changing the displayed number | Reject incompatible reuse and locate the first difference. Reproduce the pinned bundle independently. |
| ES07-B | Interrupt between evidence staging and publication, resume twice or reimport a table without its provenance | Recover exactly once or fail closed. Keep unqualified data useful for exploration without granting verified status. |

Run the matrix through equivalent written, Rust, visual and generated
programs. Exercise library calls, external providers, projection and
rebinding, optimised and reference plans, VM and supported native paths,
serial and parallel schedules, fresh and incremental compilations, warm
caches, restore, remote sessions and offline bundles. Test all applicable
interfaces including JSON, CSV, Parquet, the CLI, both installed editor
packages and visual inspection. Check that unauthorised clients cannot
recover hidden values from error messages or comparisons.

Add generated mutations for boundary times, aliases, equal values with
different origins, nested guards, partially active vectors, empty folds,
conflicting revisions, retries and exhausted resources. Compare with
hand calculations, independent implementations and small exhaustive
enumerations. Minimise failures into permanent regressions. For every
nonapplicable combination document the semantic reason and demonstrate
that it cannot be entered through another route.

## Performance qualification

**M10.9k.** Follow [P01–P09](performance.md). Define matched workloads,
budgets and regression limits before measuring. Retain existing release
measurements and rerun the previous revision under the same conditions.
Keep separate baselines for new workloads. Measure the cost of the
guarantee directly, including rejected work.

| Phase | Vary independently | Required evidence |
| --- | --- | --- |
| Compiler and editor | Graph depth, fan-out, repeated uses, guards, library size, edits and open revisions | Cold compilation, first diagnostic and edit latency distributions, queries invalidated, proof work, peak and retained bytes |
| Preparation and data | Sources, revisions, folds, joins, rows, capture size and provider latency | Time to first result, I/O, index size, sharing across arms, staged and retained memory |
| VM and engine | Population, active fraction, events, vector width, drivers, observers, residual checks and workers | Throughput, tail latency, touched dependencies, scratch and allocation counts, commit, rollback and teardown costs |
| Research | Trials, hypotheses, looks, clusters, search depth, replay horizon and evidence volume | Time and memory per trial, history growth, checkpoint cost, restart latency and cancellation response |
| Clients and storage | Live sessions, filtered views, slow readers, exports and repeated imports | Queue bounds, disclosure contention, audit volume, backpressure and memory after disconnect |

Intern and share dependency sets, retain proof edges on demand and use
indexed windows, compact IDs, column batches and reusable scratch. Keep
obligations per shared definition with distinct uses and only the
necessary dynamic state per activation. Avoid a provenance object per
scalar. No repeated graph construction, string lookup or per-event heap
allocation in warmed fixed-capacity loops. Test sparse invalidation with
large inactive populations and dense workloads separately. Bound retained
history explicitly and spill required evidence to durable storage with
backpressure. Hitting a limit never discards a safety check.

Report build profile, toolchain, hardware, inputs, seed, workers, warmups,
repetitions, variation, allocation counts, bytes and release commands.
Investigate material regressions. Require a measured remedy or evidence
that the trade-off meets the agreed workload bounds without weakening
the semantics. Include replay and independent correctness controls.

## Release decision

**M10.9l.** Have a reviewer reconstruct the inventory comparison, the
paired Sundvik experiment and a historical forecast using only the
authorised bundles. Change one premise, inject a contaminated fit,
recover a valid counterexample, explain an inconclusive search and
verify the point at which a concealed intervention first diverges.
Repeat the negative tests after optimisation, restore and export.

Publish the audit matrix, safety arguments for each rule and its
composition with the others, language and library conformance results,
reproduction commands, measured costs and a review against A01–A16,
AR01–AR09 and P01–P09. For each enforcement boundary explain why an
invalid value or stronger claim cannot pass, which assumptions are trusted
and how changing them invalidates the dependent result. Test that removing
the relevant check makes its negative control fail.

Close every audit and review finding with a linked fix and independent
retest. All Edition 1 operations need working positive paths and the
required rejection or qualification paths. A missing implementation,
blanket refusal, warning in place of enforcement, documentation-only
restriction or unmeasured performance obligation blocks completion. An
honest unknown on a genuinely unresolved research question is a required
outcome and must have its own passing test.

M11.0 editor qualification can run concurrently. M11.1 cannot freeze
interfaces until the complete matrix passes. Repeat it with fault
injection in M11.2 and from a clean distribution in M11.3. Apply the
same gate to every later Edition 1 language, library, provider, backend
and client change.
