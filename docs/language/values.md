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
| `Money<C>`, `Price<C,A>`, `CostPerLot<C,A>` | Amount, amount per share, amount per lot. Default domain `rational`. |
| `Shares<A>`, `Lots<A>`, `SharesPerLot<A>` | Instrument quantities. Default domain `int`. A supplied lot size must be a positive integer. |
| `Account<C>` | Opaque ledger account identity with currency `C`. |
| Named event type | Immutable record with exactly the declared named fields. |
| `[T]` | Finite immutable homogeneous sequence indexed by `int` from zero. |
| `func(pos x: T, y: U) -> V` | Pure callable with ordered types, argument names, positional flags and result type. |

`C` denotes a currency declaration and `A` an asset declaration. Distinct
identities are incompatible even if their names or prices coincide.
A quantity constructor accepts an additional final domain argument
`int`, `rational` or `real`, for example `Lots<EquityB, rational>`.
`SharesPerLot` permits only `int`. A type resulting from arithmetic
retains its computed domain even when the constructor has a different
default. Complex numbers are dimensionless. Constrain sequences to finite
lengths representable by `int`. Reject circular by-value field layouts.
Account IDs and event records cannot be forged from numbers.

`currency SEK;` declares two decimal places. `currency JPY(0);` declares
none. The scale must be an integer from 0 through 18. Currency-bearing
literals use major units. Multiply their exact mathematical magnitude by
10 raised to the scale **once** at the literal boundary. All subsequent
arithmetic and external minor-unit bindings use the resulting minor units.
A rational quantity can retain fractions of a minor unit. A ledger transfer
must be representable as whole minor units. No implicit settlement rounding.

## V2. Literals and inference

Remove digit separators. The mathematical value of `a.b` is the integer
formed by concatenating its digits divided by ten to the number of digits
after the dot. It has no intermediate floating-point value. A signed
literal admits the minimum signed integer as one value. A Boolean literal
has type `bool`. A string is metadata only.

1. An annotation, binding destination, parameter, assignment, domain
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

Use the following rules after literal inference. In the table, `U` and `V`
include their economic identities. Ordered quantities have integer,
rational or real domains. No operation on an account, event, sequence or
callable is permitted unless specified here or in the call and field rules.

| Expression | Type and evaluation |
| --- | --- |
| `-x` | Numeric, same type and unit. Negate each component. |
| `!p` | Boolean negation. |
| `p && q`, `p \|\| q` | Both operands Boolean. Evaluate `q` only if `p` is true for conjunction or false for disjunction. |
| `if p then x else y` | Boolean condition and a common branch type under V2. Evaluate `p` then exactly the chosen branch. |
| `x + y`, `x - y` | Same numeric type, including unit and domain. Preserve type. |
| `x * y`, `x / y` | Use the unit rules below. Two integers multiply to an integer. Other exact products and every exact division produce rational components. Two reals give a real. |
| `==`, `!=` | Same numeric type, two Booleans or two account IDs of the same currency. Compare values, both complex components or identity respectively. |
| `<`, `<=`, `>`, `>=` | Identical ordered types. Return Boolean. No tolerance. |
| `xs[i]` | Sequence and dimensionless `int`. Require `0 <= i < length(xs)`. Yield element `i` or fail. |
| `p.field` | A declared visible member, with its declared type. A missing field or forbidden read is a binding error. |

Comparisons never chain. Repeated operations at one binary precedence
level group left to right. Prefix operators group right to left. The
grammar gives `if` the widest extent. Outside short-circuiting, evaluate
operands, sequence items and postfix operations in written order. Failure
stops evaluation. Each operand occurrence is a distinct use even if it
references shared work.

**Units.** Dimensionless scalar multiplication on either side preserves
the other unit. Dividing by a scalar preserves the numerator unit. Dividing
equal units yields a scalar. The remaining signatures are exhaustive.
Products permit swapped operands. Quotients have the indicated direction.

| Product | Unit | Quotient | Unit |
| --- | --- | --- | --- |
| `Price<C,A> * Shares<A>` | `Money<C>` | `Money<C> / Price<C,A>` | `Shares<A>` |
| `Price<C,A> * SharesPerLot<A>` | `CostPerLot<C,A>` | `Money<C> / CostPerLot<C,A>` | `Lots<A>` |
| `Lots<A> * SharesPerLot<A>` | `Shares<A>` | `Shares<A> / SharesPerLot<A>` | `Lots<A>` |
| `CostPerLot<C,A> * Lots<A>` | `Money<C>` | | |

Arithmetic on complex values requires two identical complex types.
For exact integer and rational quantities only `*` and `/` perform
mixed-domain numeric arithmetic. For real quantities both domains must
be real. Convert deliberately at a boundary. No operation silently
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
  before using an input, even on a dormant path. A supplied price must be
  positive and a supplied lot size a positive integer. Apply these checks
  also to defaults, bindings and interventions. Signed differences of
  two prices or lot sizes can be zero or negative. Arithmetic domain
  checks inside expressions follow demand. Reject a statically established
  fault on a necessarily active operation at compilation. Preserve
  conditional faults with their precise path when activation is unknown.

## V5. Predefined functions

All arguments below are positional and may also be named using the labels
shown. The operations are pure. A violated value-domain condition follows
V4. No implicit broadcast, unit conversion or element-wise collection
arithmetic is defined.

| Call | Rule |
| --- | --- |
| `max(x, y)`, `min(x, y)` | Identical ordered types. Return the greater or lesser operand respectively, selecting the first on equality. |
| `floor(x)` | Ordered quantity to integer of the same unit, rounded towards negative infinity. Reject an out-of-range result. |
| `length(xs)` | Number of sequence elements as `int`. |
| `to_real(x)` | Integer or rational to correctly rounded binary64 of the same unit, where permitted by V1. |
| `cartesian(x, y)` | Two rational or two real scalars to the corresponding complex domain. |
| `real_part(z)`, `imag_part(z)` | Component of a complex value in its declared domain. |
| `sqrt(x)` | Nonnegative real scalar to correctly rounded real square root. |

Resolve these signatures after argument binding. `sqrt` expects `real`.
For `cartesian` use the expected complex component domain when available,
otherwise the domain of a typed component. Two literal components default
to `rational`. A scalar literal checked as a complex value is invalid.
Only `cartesian` constructs a complex value from scalars. Predefined
polymorphic operations must be called directly. To pass one as a callable
value, supply a function with a concrete signature.

Other named operations require a module declaration or a pinned export.
An implementation may provide libraries without introducing new syntax.
