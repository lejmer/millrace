# Mathematical computation and numerical execution

[Roadmap and acceptance](../contributing/roadmap.md#m107-mathematical-computation-and-numerical-execution)

A researcher specifies a target, inputs, measure, numeraire, payoff and
observation rights. A numerical method consumes a compatible representation
of that target. Changing representation requires evidence from its author.
Neither a similar signature nor a good fit establishes equivalence. Name
the premises supporting the representation and retain the chosen method,
budgets, convergence evidence, data vintage and stream assignment.

Run the [written examples](../../examples/numerics/README.md) through
`eval --solve`. The [method contracts](../language/numerics.md) specify
which settings, outputs and failure modes apply. The selected record
fixes one method. Rust consumers can use `Target::select` for several
representations with explicit identity and premise checks.

## Choosing work

Prefer a supplied analytic value when admissible. A characteristic function
can support inversion over a common frequency grid across strikes. A small
latent integral can use quadrature. A Markov generator and terminal and
boundary data can support a low-dimensional backward PDE. If only some
randomness can be integrated out, estimate the conditional expectation.
Randomised low-discrepancy points need an explicit coordinate assignment.
Ordinary sampling requires a sampler. The researcher controls the allowed
methods and their order. A failure during evaluation must remain visible.

For two independent return drivers on random clocks the conditional
exponent is A+ ψ+(u) + A− ψ−(−u) only under the requisite joint independence
under the selected measure. The clocks may be mutually dependent. Feedback,
news and changes of measure require rechecking the conditional law.
Keep historical estimation separate from risk-neutral valuation.

## Execution

Compile a selected checked procedure once. Extract numerical dependencies
on execution IR. Keep guards, contracts, input identities and operation
sites. Reuse prepared work across candidates when the relevant inputs agree.
Keep the plan immutable, scratch worker-local and repeated loops allocation
free. The portable evaluator is the reference. Compile compatible CPU
batches with LLVM, qualify actual SIMD and report compile cost separately.
The scheduler owns draws and commits. Accelerator targets require their own
qualification and are outside the CPU milestone.

Differentiate the executed arithmetic with forward tangents or reverse
adjoints. Bound storage for long paths by checkpointing and deterministic
recomputation. Reject unsupported discrete choices, moving discontinuities
and singular derivatives. A likelihood ratio or conditional representation
requires an explicit estimator and assumptions. Differentiating a sample
does not establish interchange with expectation.

Share a compatible path through ordered maturities. Evaluate multiple
payoffs on it. For vanilla surfaces sort each terminal sample once and
accumulate price sums by strike. Keep path dependence, cashflows, discounting
and incompatible measures explicit. Include preparation, sorting, payoff
work and memory in comparisons.

## Statistical controls

Address innovations by logical path and coordinate. Use common random
numbers only with a valid coupling. Antithetic pairs, independent randomised
point sets, strata and coupled level differences each have their own error
accounting. A control needs a known expectation and an independently chosen
coefficient. Importance weights must include the density ratio. Report
sampling uncertainty separately from bias, truncation and discretisation.

For an unbiased noisy price, expected squared residual includes the estimator
variance. Correct for it or use independent replicates. Compare candidates
on matched draws, grow sample prefixes on unresolved decisions and validate
the selected fit with fresh independent draws. Report unresolved evidence
on exhaustion. Repeated looks alone provide no fixed confidence guarantee.

Keep financial knowledge in libraries and authored models. North exercises
ordinary written functions against independent reference calculations.
Measure a two-clock Janiform-scale workload, name its simplifications and
test replay, accuracy and cost at multiple sizes. No claim about a full
Janiform calibration follows from a component benchmark.

## The real kernel interface

Use `Workspace::selected_function` and pass its entry to
`millrace::specialize`. The admitted ABI consists of dimensionless
real arguments and one dimensionless real result. Perform dimensional
normalisation at the boundary. Straight-line arithmetic, direct calls,
constant integer powers, min/max, contracts, sqrt, cos, exp, ln and erfc
retain their original sites. Literal zero/one indicators can be evaluated, with active discontinuities excluded from differentiation. Unsupported control flow fails preparation.
The general procedure VM remains available for primal evaluation.

`Repeated` compiles the operation indices affected by a changing suffix.
Bind the fixed prefix before each series. The first call evaluates the
whole kernel, then each draw executes only the scheduled operations.
A failed bind invalidates the previous prefix. A failed draw publishes
nothing and the next valid draw recomputes the full varying suffix.
For repeated inversion, `Grid::prepare` stores phase factors and roots
of unity at a cost of 24 bytes per frequency. Changing the grid needs a
new plan. The caller budgets sample and output arrays separately.

`Evaluator::value` compares argument bits. An unchanged call runs no
operations. A changed call propagates activity and evaluates only affected nodes.
Small interfaces use a word mask. Wider interfaces propagate activity
through the schedule using reusable scratch. Failure invalidates all cached values. `jvp` takes a direction,
`vjp` writes derivatives for the requested parameter prefix. Integer
choices and branch-dependent programs require a different representation.
At a tie or singular square root affecting an active input differentiation
fails, even if a surrounding cancellation might remove the kink.
Contracts restrict the domain. Derivatives describe the interior formula.

For a scalar recurrence over N supplied innovations and block width B,
`recurrence` uses B + ceil(N/B) extra doubles and three linear sweeps.
The caller owns innovations and may reuse the same schedule across trials.

## Native batches

`millrace::native::kernel_math::generate_batch` accepts a specialised
kernel. Include its generated Rust source in a
trusted consumer build. Bind `IDENTITY` and `evaluate` using
`LinkedBatch::bind`. The bound evaluator accepts one equal-length slice
per input and a provisional output slice. Never publish failed batches.
Eight-wide groups use the last valid element for unused tail lanes.
The first failing row and operation select the source error. Rebuild when
the generated arithmetic changes, including constants. The checked
portable path remains the default. Compiler vectorisation depends on
target, expression and Rust optimisation settings.

## Simulation estimators

`millrace::estimators::Design` takes the runtime realisation and a
stable driver key. Supply a separate key per independent experiment.
The caller supplies the centred control, fixed coefficient, density
ratio or conditional mean. Each lattice shift or stratified set is
one independent unit. Coupled fine and coarse levels telescope, with
a separate stream per level. Reserve a consecutive key range for levels.
`surface::simulate` reuses path states across increasing observation
times. `surface::calls` consumes a sortable terminal scratch slice.
It integrates weighted survival in O(P log P + K) for P paths and K
ordered strikes, without a path by strike matrix.

`calibration::Budget::fit` compares 2 to 512 candidate parameter sets.
Each half of a loss unit supplies the whole weighted residual vector.
Two independent halves remove the squared-error variance term. Negative
estimates are possible. Prefixes double to the stated maximum. The
winner must separate from every competitor in training and again on
a reserved verification stream. The latter must meet the width target.
The reported standard errors are diagnostics under independent units.
No coverage claim follows from stopping at a favourable comparison.
Require nondegenerate sampling and finite second moments. C candidates and
R residuals cost O(C squared + R) scratch and O(C squared + C R) reduction
work per unit, excluding the callback. Use deterministic QR for smooth
analytic residuals.
