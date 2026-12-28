# Native vectors and matrices

[Edition 1](README.md) · [Quantities](quantities.md) · [Linear systems](solve.md)

## A1. Shape and orientation

`vector<T, N>` is a column vector. `vector<T, N, row>` is a row vector.
`matrix<T, M, N>` has M rows and N columns. `row` is an orientation
marker in this slot only. Require numeric scalar elements under V1,
including complex and Q2 quantities. A nominal wrapper, Boolean, sequence
or array is not a numeric element. There is no implicit conversion between
a sequence, a vector and a one-row or one-column matrix.

An extent is a nonnegative representable integer literal, integer constant
or constant parameter, a declared space, or `?` for an unlabelled runtime
extent. For example `matrix<real, ?, 3>` has three columns. Require
each runtime extent and the element count to fit a nonnegative `int`.
Check size products before allocating. Zero extents are valid. Shape
includes rank, orientation and ordered axes even when sizes are zero or
one. It excludes stride, device, memory order and storage format.

An annotation with `?` accepts any unlabelled extent there. A value
always carries its actual extents. A fixed destination requires exact
agreement, checked at runtime when necessary. Rebinding a dynamic local
can change its dynamic extents. Join branches of the same element type,
rank, orientation and labels by retaining equal static extents and
using `?` for differing unlabelled ones unless a destination fixes them.
Check that destination on the selected path. Keep statically known
contradictions as compile-time errors even in dormant arms. Carry
unresolved shape equalities to the consuming use and check before
element operations, including when a result has no elements.
A previously typed array must match the destination component type.
There is no implicit component-wise widening of a stored array.
No implicit broadcasting, squeezing, padding, transposition or reordering.

## A2. Labelled axes

`space Basket = { EquityA, EquityB };` binds a nonempty ordered list
of distinct concrete unit identities in one dimension. A declaration
such as `space World = 3;` instead gives a positive fixed extent. Each
space has its own declaration identity, preserved by aliases. Neither
matching extents nor identical labels imply compatibility. A reversed tuple, a
different instrument of the same dimension, or an unlabelled extent of
the same length does not match. Imported data must supply the declared
labels in order. A literal in an explicitly labelled context adopts
the stated order. No positional cast can drop or invent labels on a
typed array. Permutations require explicit reconstruction.

For instrument portfolios a vector element pattern can use the vector's
own named axis in a unit argument slot. Expand the pattern separately
for each position by replacing the axis with that position's unit
before checking T4 and Q1. For example

```mr
module research.holdings;
using std.finance;

unit SEK: Currency(2);
unit A: Instrument;
unit B: Instrument;
space Basket = { A, B };

const prices: vector<Price<SEK, Basket>, Basket> = [25, 30];
const held: vector<Shares<Basket>, Basket> = [2, 1];
const total: Money<SEK> = prices' @ held;
```

The products both have unit SEK and total SEK 80. The term type may
vary by unit but must have a common scalar domain. A dynamic index into
a vector with differing component types is invalid. A compile-time
index determines one component type. `length`, orientation and transpose
do not inspect elements. Restrict patterned elements to vectors.
A matrix's elements are homogeneous, including on labelled axes.

Compare types of patterned vectors position by position. Inference for
a uniform T cannot erase varying units. An element-wise vector result
can retain differing units on its labelled axis. A contraction requires
every term of each sum to have one common type. A matrix result requires
all entries to share a type. Reject an unrepresentable result shape or
unit family. Determine the result type even for empty outputs from
the declared operand types. Reject if it cannot be uniquely determined.

## A3. Literals, indexing and evaluation

In a vector context `[a, b]` is an ordered literal of two elements in
the expected orientation. In a matrix context `[[a, b], [c, d]]` has
two rows. Check a rectangular list of row literals, each of the same
length. Use V2 per element with the expected domain, units and invariant.
An empty outer list takes a known column extent from context. Reject a
missing column extent when no row can determine it. A nonempty list
of empty rows has zero columns. Without an array expectation a bracket
literal is a sequence. There is no implicit conversion of a previously
typed sequence. To disambiguate, annotate the value or parameter.

Evaluate the base once, then indices once left to right. `v[i]` selects
a vector element, `A[i, j]` a matrix element. Require zero-based `int`
indices in range. Reject rank mismatch. There is no slicing or implicit
row selection. `length(xs)` accepts vectors and sequences. `rows(A)` and
`cols(A)` give matrix extents as `int`. A procedural `for` also accepts
a homogeneous vector in index order. Reject matrix iteration and
iteration over varying element types.

Evaluate operands once in written order, then validate shapes. Visit
vector results by increasing index and matrices by increasing row then
column. Stop at the first failing component and report its indices and
the consuming use. Include the reduction index for a failure in a sum.
All operations return immutable values. No partial array or assignment
survives failure. Views, fusion, sparsity, tiling and parallel execution
are permitted only when they preserve the specified results, guards,
failure order, authorisation and replay. A stored zero cannot excuse a
fault in a demanded operand.

## A4. Element operations and transposition

- Postfix `'` swaps matrix axes or flips vector orientation. It retains
  labels, units and complex components without conjugation. `A''` is
  identical in value to A. It is invalid on scalars and sequences.
  `conj(x)` conjugates a complex scalar or every component of an array,
  using V4 negation of the imaginary part. On ordered numbers it is
  identity. `adjoint(A)` means `conj(A)'` for an array.
- Unary minus acts element-wise. Binary `+`, `-`, `*` and `/` on arrays
  require the same rank, orientation and matching axes. Apply the scalar
  operation to corresponding entries. `hadamard(x, y)` is the two-array
  form of `*`. Multiplying by a scalar on either side or dividing an
  array by a scalar scales each entry. No other scalar lifting applies
  except exponentiation in V6.
- Equality and inequality require matching shapes and component types.
  Test component equality in index order. Empty matching arrays are
  equal. An incompatible shape fails the check. There is no ordering or
  implicit Boolean reduction. A comparison never creates a Boolean array.
- Compound assignment follows F2. For `A = A';` the destination must
  accept the transposed value, including labels. A fixed rectangular
  destination with unequal extents fails. No `'=` operator exists.

## A5. Contraction

In the following table i, j and k stand for axes, including labels.
The repeated axis k must match. Row and column designations are part
of the operand types.

| Left `@` right | Result |
| --- | --- |
| matrix(i,k) and matrix(k,j) | matrix(i,j) |
| matrix(i,k) and column(k) | column(i) |
| row(k) and matrix(k,j) | row(j) |
| row(k) and column(k) | scalar |
| column(i) and row(j) | matrix(i,j) of pairwise products |

All other combinations fail. For each contracted entry form the scalar
products `left[i,k] * right[k,j]` at increasing k. Omit nonexistent
outer indices for vectors. Multiply under V3 and accumulate by V3
addition from the first product, folding left. An empty sum is the
additive zero of the inferred product type with positive real zeros.
The outer product performs one multiplication per entry. No implicit
conjugation or reassociation. Mathematical equivalence alone cannot
justify altered rounding, overflow or diagnostics.

`dot(x, y)` means `x' @ y` and `outer(x, y)` means `x @ y'` for column
vectors. Both are bilinear. For a Hermitian inner product use
`conj(x)' @ y`. `weights' @ covariance @ weights` produces a scalar
when both covariance axes match the weights and scalar products are
compatible. A negative variance from a supplied non-positive-semidefinite
matrix remains a value unless a contract forbids it.

`matrix_power(A, n)` accepts a dimensionless square matrix with matching
axes and a nonnegative `int`. Zero yields its typed identity. For positive
n compute the half power at floor(n/2), square by `@`, then multiply
on the right by A if n is odd. Return A directly at one. Use the same
order for checked and approximate components. `A ^ n` instead applies
the power to each entry.

Shape equality, symmetry, sparsity, diagonality and definiteness are
separate facts. Use a structure-specific solver or layout only under
justified facts or a validated guard. A square shape proves none of the
other properties. The compiler cannot assume a matrix is positive
definite because of its name or a solver's preference.
