# Types and evaluation

[Edition 1](README.md) · [Expression and type productions](syntax.ebnf)

## V1. Type formation

A type is identified by its constructor, domain and ordered type
arguments after name resolution. Reject an unknown constructor, wrong
arity, invalid argument kind or an unsatisfied identity match. There
are no implicit user conversions or user-defined operator overloads.

| Type form | Domain and interpretation |
| --- | --- |
| `bool` | Exactly `true` and `false`. No numeric truth conversion. |
| `int`, `rational`, `real` | Dimensionless signed integer, exact fraction and finite binary64. |
| `complex`, `complex<D>` | An ordered pair of components of the same domain `D`, where `D` is `real` by default or `rational`. |
| `D[U]`, `qty` | Ordered numeric domain with a unit map under [Q1–Q4](quantities.md). |
| `type`, `opaque type` | Nominal wrapper, immutable record or provider-issued handle under [T1–T3](types.md). |
| Named event type | Immutable occurrence payload with exactly the declared named fields. |
| `[T]` | Finite immutable homogeneous sequence indexed by `int` from zero. |
| `vector<T, N>`, `matrix<T, M, N>` | Native arrays with shape and optional labelled axes under [A1–A5](arrays.md). |
| `func(pos x: T, y: U) -> V` | Pure callable with ordered types, argument names, positional flags and result type. |

Aliases expand under [L2](source.md#l2-modules-and-external-names).
Generic applications obey T4. Complex numbers are dimensionless.
Sequence lengths must fit nonnegative `int`. Reject circular by-value
layouts. The [standard economic vocabulary](quantities.md#q4-standard-economic-vocabulary)
uses ordinary declarations. A `Money<SEK>` literal with scale two is in
major units. Q3 converts it once to minor units before arithmetic.

## V2. Literals and inference

Remove digit separators. The mathematical value of `a.b` is the integer
formed by concatenating its digits divided by ten to the number of digits
after the dot. It has no intermediate floating-point value. A signed
literal admits the minimum signed integer as one value. A Boolean literal
has type `bool`. A string is metadata only.

1. An annotation, binding destination, parameter, assignment, constructor field, domain
   element or return type supplies an expected type. A numeric literal
   inherits a compatible numeric expectation including its unit. Without
   one an integer literal is `int` and a decimal is `rational`. Reject a
   non-integral value where an integer literal is required. Construct
   complex literals from real and imaginary components using `cartesian`.
2. For `+`, `-`, comparisons, `min`, `max` and alternative
   branches, a single nonliteral numeric operand fixes the type for a
   literal peer. With only literals use the common expected numeric type
   if available, otherwise prefer rational if either literal is decimal.
   A comparison's Boolean result supplies no numeric expectation. Parentheses
   and unary minus preserve literal context. A common expected type also
   applies to sequence elements. An empty sequence requires an expected
   sequence type. Otherwise infer from the first nonliteral element, or
   the common literal type if every element is a literal. Boolean literals
   agree only with Booleans. A common type for integer and rational branch
   results or sequence elements of the same unit is rational.
3. In products and quotients bare numeric factors are dimensionless.
   Infer each operand independently. A real operand makes an adjacent
   scalar literal real. For a purely literal scalar expression in a real
   context evaluate its components in `real`. In exact arithmetic
   `1 / 480` is a rational. An expected money type cannot turn two
   arbitrary factors into currencies. A literal in an economic product
   never acquires the other operand's unit.
4. An integer quantity can widen exactly to the same unit in `rational`
   at an assignment, argument, branch join, return or declared result.
   A plain integer value can likewise widen to `rational`. Otherwise
   require the declared type. No implicit narrowing or exact-to-real
   conversion of a typed value. Reject ambiguous solutions. Never infer
   a unit from the spelling or name of a binding.

For example `max(0, adjustment_b)` gives zero the amount's type and
`weight_a + weight_b <= 1` compares dimensionless quantities. In
`floor(purchase / lot_cost)` the quotient determines its own lot unit
before flooring. `0.004` in a rational binding is exactly `1 / 250`.

## V3. Operator signatures

Use the following rules after literal inference. Ordered quantities have integer,
rational or real domains. The following table covers scalars and
control expressions. T1–T3 extend equality. A1–A5 and S6–S9 define
arrays and linear systems. All other signatures are invalid.

| Expression | Type and evaluation |
| --- | --- |
| `-x` | Numeric, same type and unit. Negate each component. |
| `!p` | Boolean negation. |
| `p && q`, `p \|\| q` | Both operands Boolean. Evaluate `q` only if `p` is true for conjunction or false for disjunction. |
| `if p then x else y` | Boolean condition and a common branch type under V2. Evaluate `p` then exactly the chosen branch. |
| `x + y`, `x - y` | Same numeric type, including unit and domain. Preserve type. |
| `x * y`, `x / y` | Use the unit rules below. Two integers multiply to an integer. Other exact products and every exact division produce rational components. Two reals give a real. |
| `==`, `!=` | Same numeric type or two Booleans. Compare values, including both complex components. |
| `<`, `<=`, `>`, `>=` | Identical ordered types. Return Boolean. No tolerance. |
| `xs[i]` | Sequence and dimensionless `int`. Require `0 <= i < length(xs)`. Yield element `i` or fail. |
| `p.field` | A declared visible member, with its declared type. A missing field or forbidden read is a binding error. |

Comparisons never chain. Binary operations group left to right except
right-associative `^`. Prefix operators group right to left. The
grammar gives `if` the widest extent. Outside short-circuiting, evaluate
operands, sequence items and postfix operations in written order. Failure
stops evaluation. Each operand occurrence is a distinct use even if it
references shared work.

**Units.** Use [Q1](quantities.md#q1-dimensions-and-normal-forms) for
all products and quotients. The [finance declarations](../../stdlib/std/finance.mr)
are examples of this general rule. Scalar complex arithmetic is defined
by V4 and V6.

Binary arithmetic on complex values requires identical complex types except for integer powers.
Among `+`, `-`, `*` and `/`, only multiplication and division permit
mixed exact domains. A real operand requires a real peer under these
four operations. V6 governs powers. Convert deliberately at a boundary. No operation silently
changes asset, currency, clock or lot grid.

## V4. Numerical results and faults

- Integer values and rational numerators are in `[-2^63, 2^63 - 1]`.
  Rational denominators are in `[1, 2^63 - 1]`. Reduce every rational
  primitive to coprime components with positive denominator before
  checking its range. Zero is `0/1`. Compare exact values mathematically.
  Reject unrepresentable literals. Overflow, a zero divisor or an invalid
  domain in a demanded operation fails at that operation. No wraparound,
  saturation or fallback to approximate arithmetic.
- Real components use binary64 with nearest rounding and ties to even
  after each primitive, gradual underflow and signed zeros. Both zeros
  compare equal and both fail as divisors. Reject non-finite inputs,
  invalid operations and non-finite results. No contraction or reassociation
  that changes an observable result, branch, fault or evidence. Literal
  conversion rounds once from its exact scaled value.
- For `z = (a,b)` and `w = (c,d)` add and subtract componentwise.
  Multiplication gives `(a*c - b*d, a*d + b*c)`. Division first evaluates
  `q = c*c + d*d`, then `((a*c + b*d)/q, (b*c - a*d)/q)`. Evaluate
  components left to right with the rules above, including intermediate
  failures. Complex ordering, extrema and floor are invalid.
- Check external representations, unit identities, bounds and access
  before using an input, even on a dormant path. Enforce T2 and Q2.
  In `std.finance` supplied prices and lot sizes must be positive. Apply these checks
  also to defaults, bindings and interventions. Signed differences of
  two prices or lot sizes can be zero or negative. Arithmetic domain
  checks inside expressions follow demand. Reject a statically established
  fault on a necessarily active operation at compilation. Preserve
  conditional faults with their precise path when activation is unknown.

## V5. Predefined functions

All arguments below are positional and may also be named using the labels
shown. The operations are pure. A violated value-domain condition follows
V4. A1–A5 define the array built-ins and their labels. S9 defines
`rank` and `inverse`. No implicit broadcast or unit conversion is defined.

| Call | Rule |
| --- | --- |
| `max(x, y)`, `min(x, y)` | Identical ordered types. Return the greater or lesser operand respectively, selecting the first on equality. |
| `floor(x)` | Ordered quantity to integer of the same unit, rounded towards negative infinity. Reject an out-of-range result. |
| `floor(x, step, anchor)` | Largest grid point at or below `x`. |
| `ceil(x, step, anchor)` | Smallest grid point at or above `x`. |
| `round(x, step, anchor)` | Nearest grid point. A tie selects the even signed grid index. |
| `length(xs)` | Number of sequence or vector elements as `int`. |
| `to_real(x)` | Integer or rational to correctly rounded binary64 of the same unit, where permitted by V1. |
| `cartesian(x, y)` | Two rational or two real scalars with matching units produce a complex value in those units. |
| `real_part(z)`, `imag_part(z)` | Component of a complex scalar in its declared domain and units. |
| `sqrt(x)` | Nonnegative real-domain scalar. Correctly rounded square root with each unit power multiplied by `1/2` under Q1. |
| `exp(x)` | Dimensionless real exponential, correctly rounded to binary64. |
| `ln(x)` | Natural logarithm of a strictly positive dimensionless real. Return a dimensionless real. |
| `erfc(x)` | Complementary error function of a dimensionless real, evaluated directly including the positive tail. Return a dimensionless real. |
| `sin(x)` | Sine of a dimensionless real in radians. Return a dimensionless real. |
| `radix_two_fft(values)` | Forward unnormalised discrete transform of a dimensionless complex sequence. Require a power-of-two length of at least two. The exponent is -2 pi i k j / n. Reject nonfinite results. Use the public wrappers in `std.transforms.fourier`. |
| `cos(x)` | Cosine of a dimensionless real in radians. Return a dimensionless real. |

The grid consists of `anchor + k * step` for integer `k`. Require a
strictly positive step. The optional anchor defaults to zero or the
point origin. An ordered scalar and its step must have identical
normalised units. The step determines the scalar result representation.
This permits explicit projection of a real waiting time onto an exact
duration grid. An affine point requires its own ordered scalar displacement
as the step and retains its nominal point identity. A supplied anchor must
have the result type. Ordinary literal contextualisation applies.

Select the index using the exact values of all operands, including the
stored binary value of each real. Round a real result once to binary64.
Reject an unrepresentable result. For example, `round(-5, 2)` gives
`-4` and `round(-7, 2)` gives `-8`. A strictly positive duration may
round to zero. A schedule that requires a positive delay still rejects it.
The scheduler never applies any of these operations implicitly.

The constant `pi` is the nearest-even binary64 value of π. Resolve
these signatures after argument binding. `sqrt`, `exp`, `ln`, `sin` and `cos` expect
real literals. Use the pinned numerical profile for `ln` and `cos`.
Reject domain errors and nonfinite results. A typed argument to `sqrt` may carry units as above.
For `cartesian` use the expected complex component domain when available,
otherwise the domain of a typed component. Two literal components default
to `rational`. A scalar literal checked as a complex value is invalid.
Only `cartesian` constructs a complex value from scalars. Predefined
polymorphic operations must be called directly. To pass one as a callable
value, supply a function with a concrete signature.

Array operations use positional arguments with the names in A3–A5
and S9 as labels. Other operations require a declaration or pinned export.
An implementation may provide libraries without introducing new syntax.

## V6. Binding and exponentiation

| Tightest first | Grouping |
| --- | --- |
| Calls, projections, generic specialisation, indexing, postfix `'` | Left to right |
| `^` | Right to left. The right operand admits prefix operators. |
| Prefix `-` and `!` | Right to left |
| `*`, `/`, `@`, `\` | Left to right |
| `+`, `-` | Left to right |
| Equality and order comparisons | One only |
| Conjunction, then disjunction | Left to right within each level, short circuit |
| `if ... then ... else ...` | Widest extent |

`2 ^ 3 ^ 2` gives 512, `-2 ^ 2` gives −4, `(-2) ^ 2` gives 4 and
`2 ^ -3` gives the rational 1/8. A sign on the base of a power is
outside the power unless parenthesised. The signed-minimum literal
exception in V2 applies only when the sign directly forms that literal.
Assignments are statements under F2.

- For a dimensionless `int` exponent, accept any numeric base. An
  integer base yields `int` only for a statically nonnegative constant
  exponent, otherwise `rational`. Determine constant status from literals,
  declared constants, constant parameters and pure operations on these,
  without using runtime guards. Other bases keep their domain. Apply Q3
  to units. Evaluate base then exponent once, even at exponent zero.
- For negative exponents take the reciprocal first using V4 in the
  result domain. A zero base fails here. Use the mathematical absolute
  exponent, including for the minimum integer. At zero return the typed
  multiplicative identity, so `0 ^ 0` is one. At one return the promoted
  base. Otherwise compute the half power at the integer quotient by two
  once, square it, then multiply by the base on the right for odd powers.
  Apply V4 after each operation, including for complex components.
- For a dimensionless real exponent require a dimensionless real base.
  An integer literal exponent keeps its integer type even with a real
  base. A decimal literal exponent on a real base is real. For a typed
  real exponent use the correctly rounded mathematical scalar power.
  Require a nonnegative base unless the exponent is integral. Return
  one for either zero exponent, fail on zero to a negative exponent and
  preserve negative zero only for odd positive integral powers of −0.
  Reject non-finite results. Exact fractional exponents require explicit
  conversion or a defined root operation.
- An array base and a scalar exponent apply the same power to each entry,
  preserving axes. An array exponent requires a matching array base and
  operates pairwise. Require a common output domain and, for dimensioned
  entries, a single compile-time integer scalar exponent. Treat array
  integer exponents as dynamic for result typing. Use `matrix_power` for
  repeated contraction. Other power signatures are invalid.
