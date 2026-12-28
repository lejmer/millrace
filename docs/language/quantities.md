# Dimensions, units and quantities

[Edition 1](README.md) · [Types](types.md) · [Standard finance module](../../stdlib/std/finance.mr)

## Q1. Dimensions and normal forms

`dim Energy;` declares a family of compatible unit arguments. A dimension
has no runtime value. `unit MWh: Energy;` introduces one nominal basis
unit. A parameterised unit such as `unit Lot<A: Instrument>: LotCount;`
has a distinct identity per normalised argument tuple. Reject missing
or wrong-kind dimensions, recursive definitions and an unspecialised
unit in a product.

A scalar quantity has a domain and a finite map U from unit identities
to nonzero reduced rational powers. `D[U]` spells this type with an ordered
scalar domain D. The empty map is dimensionless. `D[1]` equals D.
Write a signed integer or a parenthesised fraction with the sign on
the numerator, as in `Year ^ (-1 / 2)`. Require a strictly positive
denominator. Components of the written power and each reduced result
must fit signed 64-bit integers. Reduce exactly before range checking
arithmetic results. Zero reduces to 0/1. Reject overflow and division by
zero. Decimal exponents and general expressions are invalid here.
`A ^ 2 / B` still means `(A ^ 2) / B`.

| Unit expression | Normal form |
| --- | --- |
| `A` | Map containing A with exponent 1 |
| `1` | Empty map |
| `U * V` | Add corresponding exponents |
| `U / V` | Subtract V's exponents from U's |
| `U ^ n` | Multiply each exponent by the exact power n |
| `(U)` | Normalise the enclosed expression |

Drop zero entries after each step. Powers bind first. Products and
quotients group left to right. Compare maps by exact identity and exponent,
independent of spelling, order or aliases. Equal dimensions alone never
permit addition, contraction or conversion between distinct units.
`SEK / EUR` is a rate unit. Its product with EUR has unit SEK. A price
of A times shares of B has a valid compound unit, incompatible with
money when A and B differ. No named declaration is required for a result.

## Q2. Quantity declarations

`qty ElectricityPrice<C: Currency> = rational[C / MWh];` names a
structural numeric quantity. Require a scalar representation resolving to
`int`, `rational`, `real` or a complex domain with a unit map. Reject a
second suffix on an already dimensioned representation. Both components
of a complex quantity share one unit. Multiplication and division combine
their maps under Q1. Addition and subtraction require equal units.
Ordering remains invalid.
Generic arguments obey T4. A quantity name is transparent for arithmetic.
A `type` wrapper adds nominal identity when the same representation
serves distinct roles.

A `qty` may constrain values at its declared boundaries using T2. Write
the invariant before `=`, as in `qty Count requires(value > 0) = int;`. Check
the condition whenever a value enters that named type, including a port,
field, annotated local, explicit constructor, component, parameter or
return. An alias retains the condition. A quantity constructor takes one
positional argument or `value = e` at the underlying quantity type.
It never retags an already typed scalar. A reference to a checked
quantity retains its evidence while ordinary operations return the
computed structural type. In particular two positive prices can have a
negative difference. Assigning that difference back to `Price` checks
positivity again. An anonymous equivalent unit carries no implicit price
policy. Preserve boundary predicates in interfaces, generic substitutions
and callable compatibility. No weakening through indirect calls.

## Q3. Numeric rules and scale

Each unit may declare a decimal storage scale, as in
`unit SEK: Currency(2);`. Omission means zero. Require 0 through 18.
One major unit represents ten raised to that scale in storage units.
A literal checked against unit map U is multiplied **once** by

```text
10 ^ sum(U[u] * scale(u) for u in U)
```

using exact arithmetic before V4 range checking or binary64 conversion.
Sum the scale contributions as exact powers in canonical unit order.
A nonzero literal requires a representable integer aggregate scale.
For example, the square root of a unit at scale 2 has scale 1. Two
factors at scale 1 raised to half powers together also have scale 1.
A single half power at scale 1 would require multiplying by the
irrational square root of ten. Reject a nonzero literal there, but
allow zero and results computed from typed values.
Negative exponents give reciprocal factors. Reject an inexact integer
conversion. A zero magnitude remains zero even with a large scale.
External numeric bindings are in storage units. Arithmetic, projection,
aliasing and conversions of typed values perform no second scaling.
Operations on scaled representations, including `floor`, use storage
values. A ledger transfer must settle in whole minor units.

Addition, subtraction, equality, ordering and extrema require matching
maps and the scalar rules of V3. Multiplication adds maps. Division
subtracts them. The domain is determined independently by V3. A power
of a dimensioned base requires a compile-time integer exponent and
multiplies the map by that exponent. A square root halves every exponent
exactly, including odd or fractional powers. The same algebra applies
to array components.
No automatic rounding, lot conversion or conversion between named units
is permitted. A typed conversion factor must supply the required ratio.

## Q4. Standard economic vocabulary

The [std.finance interface](../../stdlib/std/finance.mr) is normative library
source. Import it explicitly. It supplies `Currency`, `Instrument` and
`LotCount` dimensions, an instrument-specific `Lot` unit family, numeric
quantities and the opaque account interface. The manifest pins this
module and the provider for account operations. A different module
declaring the same strings does not acquire the authority of the standard
library. Settlement checks the resolved standard identities.

| Type | Default representation |
| --- | --- |
| `Money<C>` | `rational[C]` |
| `Shares<A>` | `int[A]` |
| `Lots<A>` | `int[Lot<A>]` |
| `Price<C,A>` | Positive `rational[C / A]` at the boundary |
| `SharesPerLot<A>` | Positive `int[A / Lot<A>]` at the boundary |
| `CostPerLot<C,A>` | `rational[C / Lot<A>]` |
| `Account<C>` | T3 handle scoped to one currency and ledger authority |

The final optional domain argument on numeric declarations other than
`SharesPerLot` selects the representation. For a lot of two shares at
SEK 25, multiplying the price by the lot size cancels A, leaving
5,000 minor units per lot. Dividing SEK 48 by this cost gives exactly
24/25 lots. Flooring produces zero whole lots. This follows from Q1–Q3
without a special product table.

The spelling `unit SEK: Currency(2);` replaces `currency SEK;` and
`unit EquityA: Instrument;` replaces `asset EquityA;`. The earlier
draft spellings have no declaration grammar. Currency, security,
electricity and other application vocabularies use the same machinery.
