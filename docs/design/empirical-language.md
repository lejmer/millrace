# M10.6a · Language decisions

[Delivery plan](empirical-data.md) · [Time and clocks](empirical-time.md) ·
[Data and information](empirical-queries.md) · [Current reference](../language/README.md)

**Design record.** The [language reference](../language/README.md) and
[grammar](../language/syntax.ebnf) give the implemented spellings.
This record explains the choices and includes illustrative fragments.
See [component responsibilities](architecture.md#empirical-data-and-hybrid-modelling)
for the division of work between the compiler, library, and host.

**Agreed [information contracts](empirical-queries.md#information-contracts)**
use guarded dependencies, explicit allowlists and observer-aware cutoffs.
The researcher specifies [named partitions and roles](empirical-queries.md#explicit-research-samples).
Fitting is a study operation over named partitions. The
[objective](../language/empirical.md#user-defined-scalar-objectives)
can be a written function. No additional declaration keyword is needed.
See [type names and methods](#type-names-and-methods), [views and lambdas](empirical-queries.md#views-and-query-composition),
[collection keys](empirical-queries.md#collection-keys-and-traversal)
and [structural dataset types](empirical-queries.md#structural-dataset-types).
Update these notes when a design choice is made.
Record the reason, an example and a failing case while the context is fresh.

## Design sequence

These are discussion and specification steps inside [M10.6a](empirical-data.md#language-and-reference-cases).
The delivery order M10.6b–l and its acceptance cases still apply.

| Step | Evidence to carry into the draft |
| --- | --- |
| a1 · Language and time | This page and [time](empirical-time.md). Cover general types, exact scheduling, civil dates, financial conventions and their failure modes. |
| a2 · Schemas and identity | [Data contracts](empirical-queries.md#schemas-and-sources). Include keys, nulls, units, nominal identities and reproducible encodings. |
| a3 · Sources | Exercise inline and reusable mappings, snapshots, physical overrides, observer permissions and immutable identity domains. |
| a4 · Queries | Apply the agreed view types, callables and collections. Specify information contexts, cardinality, windows, ordering, revisions and derived data. |
| a5 · Bindings and clocks | Connect observed and simulated ports. Work through [observation and evolution clocks](empirical-time.md#observation-and-evolution-clocks) and checkpointed delivery. |
| a6 · Fitting | Discuss [estimation](empirical-data.md#estimation) and [calibration](empirical-data.md#calibration) separately. Define fitted parameter identity, measures, uncertainty and reuse. |
| a7 · Experiments | Specify [samples](empirical-data.md#research-samples), ensembles, predictions, validation, holdout isolation and falsification. |
| a8 · Integration | Complete the draft EBNF, semantic IR mapping, diagnostics, worked studies, negative controls and architectural review. |

Keep a hand-checkable single contract with a revised quote and a second study
mixing observed rates, simulated prices, releases and a derived spread.
Separate models, experiments and hypotheses into modules. Prove the same
semantics through the written and Rust frontends. Before shipping a feature,
promote its complete rules and checks together. Do not retain duplicate
spellings for replaced constructs in this pre-release language.

## Construction and syntax

- Remove `::` for specialisation. Use `f<real>(x)`, `Money<SEK>(100)`
  and `Pair<real> { left = x, right = y }`. Parse a candidate argument
  list using token kinds and its syntactically valid followers. Preserve
  comparisons without consulting symbols or eagerly lexing the file.
  Test nested closers, comparison chains, ambiguous followers, grouping
  and incomplete editor input against the [Bray parser](https://github.com/lejmer/bray/blob/develop/crates/bray-parser/src/parser/expression/postfix.rs).
- Construct records and events with braces. Keep parentheses for function
  calls, model instantiation and scalar or quantity construction. Put
  declarations and field definitions inside the body. Keep preconditions
  and postconditions between the signature and the body.
- Write multiline calls, parameters, initialisers and collections with
  one item per line, trailing commas and four-space indentation. Align by
  nesting level. Put multiline opening braces on their own line, including
  after `return TypeName`. Keep short expressions compact.
- Strings are immutable compile-time values. Support literals, named
  constants and folded concatenation with `+` in constant initialisers.
  Intern constants. Enforce the narrower [mapping syntax](empirical-queries.md#encodings-and-identity)
  at the use site. Descriptive metadata carries no proof or operational
  effect. Declare units, constraints, access and provenance explicitly.

```millrace
const root = "data/";
const source = root + "north.parquet";

func months(pos count: int) -> Months
{
    return Months
    {
        count = count,
    };
}
```

## Type names and methods

Use `snake_case` for compiler-provided types and type forms such as
`int`, `real`, `complex`, `vector`, `matrix` and `view`, even when the
library supplies methods. Use `PascalCase` for source-defined types,
including `Duration`, `Instant`, `Iterator`, `Step`, `Map` and `Set`,
and for enum members. Compiler recognition preserves this distinction.
Functions, methods and built-in parameter categories use `snake_case`,
for example `unfold`, `is_present` and `ordered_scalar`.

Declare methods inside types. A leading `pos` parameter alone never turns
a free function into a method. Follow [Bray's implicit receiver](https://github.com/lejmer/bray/blob/develop/docs/language/callables/methods.md)
with one read-only receiver mode. Supply `self` inside the instance method
and resolve `Self` to the enclosing type with its current generic arguments.
The author writes only ordinary arguments. Use the same purity,
contracts and evaluation rules as for functions.

```millrace
type Interval<T: ordered_scalar>
    requires(lower <= upper)
{
    lower: T;
    upper: T;

    static func singleton(pos value: T) -> Self
    {
        return Self
        {
            lower = value,
            upper = value,
        };
    }

    func contains(pos value: T) -> bool
        = self.lower <= value && value <= self.upper;

    func overlaps(pos other: Self) -> bool
        = self.lower <= other.upper && other.lower <= self.upper;
}
```

Call `Interval<real>.singleton(10.0)` through the type. A `static func`
has access to `Self` and the enclosing type parameters. Reject `self`
in its body and contracts. In `Interval<real>`, `overlaps` accepts another `Interval<real>`.
Reject `Interval<int>` in its place. Keep receiver evaluation single
and observable values immutable. Passing a small scalar in a register
or sharing a large immutable buffer must have the same meaning. No
borrow annotations or observable reference identity are required.

### Compiler-known symbols

**Implemented catalogue.** The
[manifest](../../crates/millrace-symbols/catalog/manifest) lists the
ambient and recognized declarations in dependency order. A declaration
line gives its provider, Rust identity, kind, spelling and storage
signature. A method line gives its operation, owner, member name,
visibility and argument labels. A leading `+` permits positional passing.
The generator rejects duplicate identities or members and unknown owners.
The frontend library build checks exported declaration kinds, generic
parameters, fields in wire order, variants and dataset roles against
Millrace syntax nodes. The generated view method lookup feeds the
ordinary argument binder, including private cursor operations.

The catalogue follows Bray's manifest convention. Bray's declaration
reader also links its syntax, parser and diagnostic crates. Millrace uses
a small line reader for the manifest entries and its own existing parser
for library signatures. Cargo tracks each listed input and generates
into the build directory, avoiding a second checked-in copy.


Use a small internal declaration catalogue, following the pattern of
[Bray's catalogue](https://github.com/lejmer/bray/tree/develop/crates/bray-compiler-known/catalog)
and [generation check](https://github.com/lejmer/bray/blob/develop/crates/bray-compiler-known/build.rs).
Do not introduce an `intrinsic` keyword. Keep the catalogue independent
of ordinary user syntax. Start from the reusable parts of Bray's manifest,
declaration reader, generator and freshness checks. Review their dependencies
before porting. Supply Millrace's own declarations and semantic bindings.
Distinguish compiler-supplied declarations from
source declarations recognised by canonical module and symbol identity.
For example, the compiler supplies `real` and recognises `std.time.Instant`.
Naming a user type `Instant` must not confer scheduling semantics.

Record declaration kinds, owners, generic signatures and any required
representation or operation bindings. Associate library methods with
compiler-provided types and forms such as `view D` through this registry.
Keep derived operations in ordinary Millrace where expressible. Generate
typed lookups for the compiler and check for stale output, missing or
duplicate entries and mismatched library signatures. Share resolved
identities across frontends, analysis and lowering. Avoid repeated name
lookups in execution. A catalogue entry confers no user permission to
replace a built-in or expose an unrestricted view.

User methods belong to the nominal owner. Call cross-module helpers as
ordinary functions. An import cannot add a method to another module's
type or silently change which method an existing call uses.

## Generic parameters and numerical domains

Express the relationship once in the signature. Avoid `typeof` or
`type_of` expressions that duplicate the implementation. Keep the existing
substitution and specialisation model in [T4](../language/types.md#t4-generics).
Do not introduce a trait system, overloadable arithmetic, runtime type
dictionaries or a new system of generic predicate constraints. Defer
extending predicate generics beyond their existing capabilities.

| Form | Meaning |
| --- | --- |
| `T` | Any well-formed value type |
| `T: scalar` | Dimensionless numerical representation, ordered or complex |
| `T: ordered_scalar` | `int`, `rational` or `real`. Replaces `numeric`, including in the standard library |
| `Z: complex` | `complex<rational>` or `complex<real>` |
| `Z: complex<D>` | Complex representation with component domain `D`. The type pattern `complex<D>` can also bind `D` directly |
| `Q: qty` | Quantity type |
| `P: point`, `P: point<D>` | Affine point, optionally binding its displacement type |
| `D: dataset<T>` | A named or inferred observation schema with payload `T`. Use `view D` to preserve that schema across parameters and results |
| `S: space` | Nominal coordinate space |
| `U: unit` | Normalised unit expression, including products, quotients, rational powers and the dimensionless identity |
| `C: Currency` | A unit of the declared dimension `Currency` |
| `const N: int` | Compile-time nonnegative integer as in T4 |

A bound such as `Z: complex` ranges over the family. A concrete `complex`
type still defaults to real components. Check dependent operations after
substitution. Require a unique inferred solution or explicit arguments.
For example, the result unit alone cannot generally identify both `U` and
`V` of `U / V`. Keep inference bounded and avoid speculative search.

```millrace
func product<T: scalar, U: unit, V: unit>(
    x: T[U],
    y: T[V],
) -> T[U * V]
    = x * y;

func squared_magnitude<D, U: unit>(
    pos z: complex<D>[U],
) -> D[U ^ 2]
{
    let x = real_part(z);
    let y = imag_part(z);

    return x * x + y * y;
}
```

Separate numerical representation from the normalised unit map. For [dimensioned complex values](../language/quantities.md#q2-quantity-declarations),
use one shared unit map. Both components have the same unit.
`real_part` and `imag_part` retain it, as does `conj`. Addition and
subtraction require compatible representations and equal units. Multiply
and divide unit maps as for ordered quantities. Preserve exact versus
approximate domains, overflow behaviour and the prohibition on ordering
complex numbers. For instance, complex voltage divided by complex current
has the unit `Volt / Ampere`. Do not permit adding voltage to current.

## Spaces and points

Replace `axis` with `space`. A space gives a coordinate count, order and
optional labels. Two declarations with identical extents or labels still
have different identities. An alias preserves identity. Retain the unit
checks of labelled array operations, including named coordinate access.
Resolve known labels and compatible shapes during compilation.

```millrace
space World = 3;
space Local = 3;
space Portfolio = { EquityA, EquityB };

point Position: vector<Distance, World>;
point LocalPosition: vector<Distance, Local>;

const start: Position = origin;
const reference = origin<LocalPosition>;

func displacement<D, P: point<D>>(
    start: P,
    end: P,
) -> D
    = end - start;
```

A `matrix<real, World, Local>` can map a local displacement to a world
displacement. Translating a position also requires an explicit relationship
between origins. A three-component vector alone cannot establish either
relationship. Distinguish scalar displacement domains through units,
including parameterised units for independent clocks.

A `point` declaration gives an affine coordinate system with scalar or
vector displacement. Identity includes the declaration and its arguments.
Separate origins can share a displacement type. `origin` is a contextual
expression denoting zero displacement in the requested system. Infer the
point from context or write `origin<P>`. Reject an ambiguous origin.

| Operation | Rule |
| --- | --- |
| `p - q` | The same point type yields its displacement |
| `p + d`, `d + p`, `p - d` | Compatible displacement yields the same point type |
| Displacement arithmetic | Ordinary unit and space rules apply |
| Equality | Same point type |
| Ordering | Same point type with ordered scalar displacement |

Reject adding points, scaling a point, subtracting across origins, or
mixing displacement spaces. Use explicit conversions. Lower to ordinary
scalar or array operations where layout and checked arithmetic permit.
Preserve nominal identities in diagnostics even after erasure.

## Enums, matching and block expressions

Use nominal closed `enum` types with equality and compact internal codes.
External codes belong in `mapping`. Do not add backed enums, implicit
numeric casts, ordering or arithmetic on variants.

```millrace
enum OrderSide
{
    Buy;
    Sell;
}

let direction = match observed_side
{
    case ?OrderSide.Buy { yield 1; }
    case ?OrderSide.Sell { yield -1; }
    case none { yield 0; }
};
```

Follow [Bray matching](https://github.com/lejmer/bray/blob/develop/docs/language/expressions/match-expressions.md).
Evaluate the subject once, try arms in order and evaluate a `when` guard
only after its pattern matches. Support `_`. Diagnose unreachable arms
and missing coverage. Conditional guards alone cannot establish coverage
unless proved true. Keep short arms on one line and adjacent arms together
without blank lines between them.

An arm body is an ordinary block expression. Allow block expressions in
every expression position, including declarative equations, with the
enclosing purity, dependency and evaluation restrictions. Each creates a
lexical scope. All normally completing paths supply compatible values.

```millrace
let discount =
{
    if preferred
    {
        yield 0.15;
    }

    yield 0.05;
};
```

`yield` targets the nearest block expression. A statement block such as
the `if` body above does not intercept it. `return` exits the enclosing
function. Reject either outside its permitted context.

## Nullable values

Adopt Bray's [type form](https://github.com/lejmer/bray/blob/develop/docs/language/types/type-forms.md#nullable-type-form),
[patterns](https://github.com/lejmer/bray/blob/develop/docs/language/patterns/nullable-patterns.md)
and [propagation](https://github.com/lejmer/bray/blob/develop/docs/language/expressions/nullable-and-absence-expressions.md)
for Millrace values.

- `T?` is a type form. A `T` initialises its present state. `none` needs
  an expected nullable type and is a valid initialised state. A nullable
  conversion preserves absence and converts a present value under the
  ordinary explicit conversion rules.
- `value.is_present()` and `value.is_absent()` inspect state once.
  `?pattern` matches a present value, `none` matches absence, and a bare
  binding binds the whole nullable. Cover both states exhaustively.
- Postfix `expression?` evaluates once. Continue with the contained value
  or propagate `none` to the nearest enclosing nullable result boundary.
  At a function boundary this returns absence. At a nullable block
  expression it yields absence to that block. Reject propagation without
  a suitable boundary. Use the explicit, checked `.required()` for a mandatory value. No
  implicit propagation through
  member access, arithmetic, indexing, calls or construction.
- Preserve `vector<real, ?>?` as a nullable vector with dynamic extent.
  Distinguish extent, type suffix, pattern prefix and propagation in the
  grammar. Use compact validity masks in bulk storage where applicable.

```millrace
let spread: rational? =
{
    let quote = latest?;
    let bid = quote.bid?;
    let ask = quote.ask?;

    yield (ask - bid) / bid;
};
```

Here `latest` is a nullable record with nullable rational prices of the
same unit. The block distinguishes no visible record from an absent
field until explicitly propagating both as absence. A zero denominator
still fails. See [missing data](empirical-queries.md#absence-and-failure)
for import and visibility rules.
