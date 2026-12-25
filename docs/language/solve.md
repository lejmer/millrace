# Left division and linear systems

[Edition 1](README.md) · [Array operations](arrays.md) · [Worked cases](conformance.md#linear-system-oracles)

## S6. Signature and units

`A \ B` solves for X in `A @ X ≈ B`. The left operand is a matrix
with m rows and n columns. Match the equation axis of B to the row
axis of A under A1–A2. Positional agreement by length cannot align
different labels. Both operands must have homogeneous component types.
A row vector is invalid as a right-hand side. No scalar left division.
For example `A \ B @ D` groups as `(A \ B) @ D`.

| B | X |
| --- | --- |
| Column vector on the m equations | Column vector on the n unknowns |
| Matrix with m rows and p columns | Matrix with n rows and the same p-column axis |

All right-hand sides use the same coefficient matrix, effective rank
and numerical policy. Solve independently by column in logical order.
There is no coupling or implicit weighting of equations. Retain the
matrix shape even for one column. The solution unit map is U(B) minus
U(A), since each term of `A @ X` must have the unit of B. Use storage
magnitudes consistently. Never scale individual equations to change
their contribution to the objective.

Two exact ordered domains yield `rational`, including two integer arrays.
Two real domains yield `real`. Two identical complex domains yield that
complex domain. Reject all other combinations. A solve is one numerical
primitive. Internal factorisation steps are private. The component
range and representability checks of V4 apply to the selected solution.
An unrepresentable result fails. Numerical work cannot silently change
domain, use regularisation, choose a basic solution, or drop a column.

## S7. Unique selection rule

Let H denote conjugate transpose, equal to ordinary transpose over
ordered domains. Define C as A for exact arithmetic and the effective
matrix in S8 for real or approximate complex arithmetic. For each column
b choose the unique x by the following lexicographic minimisation.

1. Minimise the sum of squared magnitudes of `C @ x - b`.
2. Among all minimisers, minimise the sum of squared magnitudes of x.

Equivalently require both `Cᴴ (C x - b) = 0` and `x ∈ range(Cᴴ)` over
the mathematical component field. These equations define the reference
answer. They do not prescribe forming the normal equations. The full
answer is the Moore–Penrose solution `C⁺ B`. For complex entries use
squared modulus and the Hermitian inner product even though source `'`
alone never conjugates.

| Effective system of rank r | Required answer |
| --- | --- |
| Square, r = m = n | Unique exact solution of the mathematical system |
| Tall, r = n < m | Unique least-squares minimiser, with zero residual when consistent |
| Wide, r = m < n | Minimum-norm member of the exact solution set |
| Any shape, r below min(m,n), consistent | Minimum-norm exact solution, including singular square systems |
| Any shape, r below min(m,n), inconsistent | Minimum-norm least-squares minimiser, including singular square systems |
| r = 0 | All solution components are zero. Residual is −b. |

When n is zero return the empty unknown axis. When m is zero choose
the zero solution. With zero right-hand sides return n by zero.
Type and axis checks still apply. The effective coefficient rank is
independent of the number of right-hand sides. An empty right-hand side
requires no factorisation unless rank evidence is independently requested.

Inconsistency, nonuniqueness and singularity alone never fail `\`.
The language makes no claim that `A @ (A \ B) == B`. Require a residual
or rank condition explicitly when an application needs one. Squared
norms here are mathematical quantities. Intermediate overflow in a naive
sum of squares does not establish that the answer is unrepresentable.

## S8. Rank and numerical acceptance

**Exact.** Use algebraic rank and exact minimisation with no cutoff.
A candidate x is correct iff the two conditions in S7 hold exactly.
Rational inputs admit rational solutions, including complex pairs of
rationals. Reduce only the output components for the bounded V4 result
test. Internal widening is allowed. Exhaustion of the declared work or
memory budget is a diagnosed failure.

**Approximate.** Interpret finite binary64 inputs as their exact stored
values. Let `d = max(1, m, n)`, `e = d · 2⁻⁵²`. Require `e < 1`.
Let `s` be the largest singular value of A, zero for an empty or zero
matrix. Define the cutoff `τ = e · s` in mathematical arithmetic.
In a singular value decomposition retain exactly the singular values
**strictly greater** than τ. Set all others, including ties, to zero
to obtain C. Effective rank r counts retained values. For each retained
triplet `(u, σ, v)` sum `v (uᴴ b) / σ` to obtain the mathematical
reference x₀. Discarding an entire equal-value group makes the definition
independent of a choice of basis. Never use a backend's default cutoff.

When r is zero return positive zeros. Otherwise let `t` be the smallest
retained singular value, `κ = s / t` and
`δ = min(1/8, 64 · e · κ)`. For each right-hand side the finite computed
column y must satisfy both bounds in mathematical Euclidean norm.

```text
||y − x₀||₂       ≤ δ · max(||x₀||₂, ||b||₂ / s) + √(2n) · 2⁻¹⁰⁷⁴
||C y − C x₀||₂   ≤ 64 · e · (s · ||y||₂ + ||b||₂) + s · √(2n) · 2⁻¹⁰⁷⁴
```

Return positive zeros for an all-zero b. The first bound controls drift
in the null space. The second controls the fitted values even for an
ill-conditioned retained subspace. Neither requires a small residual for
an inconsistent system. These constants define Edition 1 acceptance.
They are independent of any tolerance the program uses in a contract.

Use any solver that meets this contract. A certified bound, structure
proof or equivalent computation can establish rank and accuracy without
constructing the reference SVD. If an uncertainty interval straddles the
cutoff, refine the decision or establish an exact tie. If rank or either
bound remains undecidable within the declared solver budget, fail the
demanded solve with an accuracy diagnostic. Never guess a rank or publish
the last iterate. Preserve the selected numerical profile, method, version,
reduction order and reproducibility guarantee. The same pinned replay
must reproduce the same decisions. Check downstream predicates on the
actual returned values. A proof independent of the numerical profile
must cover every permitted result.

## S9. Evidence and failure

For each demanded solve with at least one right-hand side, retain or
make reproducible the use, dimensions, axes, domain, method, effective
rank, cutoff, discarded spectrum bounds for approximate solves and
residual norms against the **original** A. Exact squared norms may be
reported as fractions. For approximate results supply the error bounds
or the justification for meeting them. Preserve per-column attribution.
Report rank below min(m,n) as a warning with the selected minimum-norm
policy, including exact rank deficiency. A wide full-row-rank problem
has nonunique solutions by shape and needs no rank-loss warning.

`rank(A)` yields this effective rank as `int` without issuing a warning
for the property being inspected. `inverse(A)` requires square A with
full effective rank and uses `A \ I` with the correctly labelled identity
on the equation axis. Use dimensionless identity entries in A's scalar
domain, with zero imaginary components for complex values. The result
swaps axes and inverts units. Failure
of this rank condition is an error. Neither `inverse` nor `rank`
implicitly handles sequences, vectors or patterned components.

Diagnose a known active failure at compilation. Otherwise check demanded
operations at runtime before publishing any component or assignment.
Distinguish shape or unit mismatch, failed inverse rank, unresolved
cutoff, nonconvergence, inaccurate result, resource exhaustion and
unrepresentable output. Include the failing column when applicable.
A dormant solve makes no draw, warning or numerical failure. A symbolic
query without adequate proof retains its open obligation under R5.
