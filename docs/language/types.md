# Type declarations and generic parameters

[Edition 1](README.md) · [Names](source.md) · [Units](quantities.md) · [Arrays](arrays.md)

## T1. Type identity

Resolve names and transparent aliases before comparing types. Structural
types agree when their constructors and ordered arguments agree under
V1, Q1–Q4 and A1. Distinct types, records, events and opaque types are
nominal. Their identity is the defining module and declaration identity
with its pinned revision and normalised arguments. Sharing a spelling,
layout or field list does not make two declarations compatible.

Model signatures `model(x: real, y: int) -> real` are structural.
Compare input names and types as a set and compare result types exactly.
Reject duplicate labels and `pos`. A model and a function are distinct
even when all arguments agree. A tuple type `(A, B)` has at least two
ordered components. Index with a zero-based constant integer in range.
Projection preserves tuple nesting and the distinction between an
unbound selection and its result.

| Declaration | Construction and access |
| --- | --- |
| `alias Weight = rational;` | Interchangeable with the target. An alias of a constructor forwards that constructor. |
| `type Weight = rational;` | `Weight(x)` or `Weight(value = x)` checks one representation value. `w.value` explicitly projects it. |
| `type Pair<T> { left: T; right: T; }` | `Pair { left = a, right = b }` binds every field once by name. Read with `p.left` and `p.right`. |
| `opaque type Handle;` | Only a registered authority for this identity can issue or validate a handle. No source representation or constructor. |
| `event Payment { ... }` | A nominal payload under M3. Delivery, occurrence and time are separate runtime data. |

An `enum` declares a nonempty closed set of distinct member names.
Qualify a member with its type, including through an alias. Same-type
equality and inequality are defined. Arithmetic, ordering, numeric
conversions and external codes implied by declaration order are invalid.
Internal codes have no source meaning.

### Nullable values

`T?` has the states absent and present with payload T. Initialise a
present value using ordinary assignment to T. The literal `none` needs
a nullable contextual type. Nested nullable states are invalid, including
through aliases. In `vector<real, ?>?` the inner question mark indicates
dynamic extent and the outer one indicates absence. In a callable
signature a suffix on the result belongs to the result type. Use a
named callable alias to make the callable itself nullable.

`v.is_present()` and `v.is_absent()` inspect the state. Postfix `v?`
evaluates v once. A present payload continues as T. Absence immediately
yields `none` from the nearest enclosing block expression whose nullable
result is established at that point. When there is no such block it
returns `none` from a nullable function and checks its postconditions.
Reject propagation without a boundary. No operation on T implicitly
extracts a payload. A quantity invariant applies only to present values.

A distinct type wraps any well-formed value type. No implicit construction,
unwrapping, inheritance, forwarded operators or field flattening occurs.
Equality and inequality of two values of the same distinct type delegate
to the representation when it admits equality. No other operators are
inherited. Record equality requires identical nominal types and comparable
fields. Compare corresponding fields in declaration order, stopping at
the first difference. A callable field prevents record equality. Event
comparison remains invalid.

A record has at least one field. Reject repeated names, missing or extra
fields, positional field arguments, assignment to a field or index, and
any by-value layout cycle, including through wrappers, records, events,
arrays or sequences. A callable signature does not embed its arguments
by value. A field projection on a temporary evaluates its receiver once.
Fields of a visible record are readable subject to the receiver's access
rights. Rebuild a record to change a field. Rebinding a mutable local
changes neither shared values nor previous snapshots.

## T2. Invariants and construction

Place invariants immediately after the name and any generic parameters.
For a distinct type or a `qty` (Q2), write them before `= representation`.
For a record, write them before the field block. Resolve the representation
or field types before checking the invariants, regardless of textual order.
Each clause contains one or more Boolean conditions. Multiple
conditions are conjunctive. `static requires` demands proof at compilation.
No result, postcondition, activation state or implicit receiver is in
scope. In a representation clause `value` denotes the underlying value.
In a record clause the field names denote the bound values. Fields may
appear later in the text. In both forms generic parameters, constants
and visible pure operations are available.

1. Bind arguments, check names and types and evaluate expressions once
   in written order. Use parentheses for distinct wrappers and quantities.
   Initialise records and events with braces. Each field must appear
   exactly once by name. Apply T4 to explicit and inferred specialisations.
   In an `if` or `for` statement header, group a record expression with
   parentheses so its brace cannot start the statement body. Constructors cannot be stored as callable values.
2. Check nested values, then the new invariant uses under
   [F5](functions.md#f5-discharge-and-enforcement). Reject circular
   construction or proof. A fixed violation or missing mandatory proof
   is a compile-time error. A deferred failure aborts construction before
   any use, return, publication or effect. Preserve construction and
   clause locations. A failed operation inside an invariant keeps its
   own fault.
3. Enforce the same checks for constant evaluation, external decoding,
   builder inputs, event payloads, defaults and results crossing a
   boundary. An unchecked external value supplies no proof. A static
   invariant on an external value requires an independent proof for
   every permitted input. A checked immutable nominal value of the same
   revision may reuse its evidence.

## T3. Opaque values and authority

An opaque declaration specifies a nominal interface. The manifest maps
each used identity to a versioned provider, scope, validity and permission
checks and authorised operations. Reject a missing or incompatible provider
before the dependent run. Copying a handle copies its identity and grants
no rights. At ingress validate identity, arguments, owner, lifetime and
scope. Revalidate permission and liveness at protected operations. Replaying
a run uses its pinned authority and state.

Only equality and inequality of identical opaque types are intrinsic.
Compare provider-scoped identities. Ordering, numeric casts, field reads,
record literals and arbitrary byte construction are invalid. An alias,
wrapper, pure function or imported module cannot confer authority.
A library can expose typed acquisition or lookup operations under L2.
A pure call cannot allocate a live economic resource or mutate a ledger.

## T4. Generics

Type, alias, opaque type, unit, quantity, function and predicate declarations
can bind a nonempty parameter list immediately after the name. Bind names
once, left to right, in a scope enclosing the signature, representation,
invariants, contracts and body. Reject shadowing, forward defaults, repeated
names and a non-defaulted parameter after a defaulted one.

| Parameter | Admissible argument |
| --- | --- |
| `T` | One well-formed value type. |
| `U: unit` | A normalised unit product, including the identity. |
| `P: point`, `P: point<D>` | Any point, optionally binding the displacement to an earlier parameter. |
| `S: space` | A declared coordinate space, including an alias. |
| `Q: qty` | A numerical quantity including a dimensionless quantity. |
| `T: scalar` | Any dimensionless numerical representation, including complex. |
| `Z: complex<D>` | A complex representation with component domain `D` given by an earlier parameter, `real` or `rational`. |
| `Z: complex` | A dimensionless complex representation with rational or real components. |
| `D: ordered_scalar` | One dimensionless ordered scalar domain among `int`, `rational` and `real`. |
| `C: Currency` | A unit belonging to the resolved `dim Currency`. The same rule applies to any declared dimension. |
| `const N: int` | A nonnegative representable integer literal, named compile-time integer constant or enclosing constant parameter. |

`scalar` and `ordered_scalar` name representation families in bounds.
For a constant parameter the path after `:` must resolve to `int`.
The `?` argument is legal only in an array extent slot. Generic
parameters never bind to `?` as a constant. Only type and numeric
parameters admit `= Type` defaults. Resolve defaults
in the declaring environment after substituting earlier parameters.
Use `T` for unconstrained types, including complex and arrays. There
are no user-defined constraints on operations, traits, higher-kinded
parameters, implicit dictionaries or overload search. A `requires`
condition on a value cannot add a type operation.

Type applications use `Pair<real>`. At an expression use `f<real, 3>(x)`
or `Pair<real> { left = x, right = y }` for explicit arguments. A complete type argument list
after a name takes precedence over comparison when followed by a call,
index, member access, transpose, plus, minus, comma, semicolon, closing delimiter,
`then`, `else`, equality, inequality or end of input. Otherwise parse
`<` as comparison. The decision uses tokens alone. A specialisation suffix follows
a named generic callable or constructor exactly once. It may also name a
fully specialised function as a value. A bare unapplied generic function
requires a direct call or a unique expected callable signature.

- For a free unit argument write a single declared basis or
  `unit[M / S]`, `unit[M ^ (1 / 2)]` or `unit[1]`. Infer a sole
  remaining unknown by dividing the actual unit by the known product
  and dividing each residual exponent by the unknown's nonzero power.
  Reject inconsistent or underdetermined substitutions. A dimension
  bound still requires a single matching basis.
- Supply explicit arguments in declaration order. Apply only trailing
  defaults to omitted explicit slots. In type position there is no
  inference from later uses. Reject wrong kinds, extra arguments and
  unsupplied required slots.
- In a call without explicit specialisation, first associate written
  arguments with parameters by F1. Match the parameter type patterns
  against the static types of supplied values and the requested result
  type if available. Match named constructors structurally after alias
  expansion, nominal IDs exactly and fixed extents by equality. A
  repeated parameter must agree at all occurrences. An anonymous dynamic
  extent cannot establish a constant. Do not infer from omitted arguments.
- For a quantity pattern, match a known applied quantity's arguments
  or solve Q1 unit equality by cancelling known factors. Infer a unit
  parameter only from a single remaining factor of the required dimension
  whose exponent equals the parameter's nonzero reduced power. For
  example, matching `T ^ (1 / 2)` to `Year ^ (2 / 4)` binds `T` to
  `Year`. Repeat until fixed.
  Explicit type arguments resolve cases that require search.
- Defer contextual literals while a peer or result can fix their type.
  Otherwise apply V2 defaults, then generic defaults to still unbound
  parameters. Check every substituted argument including default
  expressions, widening and dynamic shape checks. A conflict or missing
  unique solution is a compile-time error. No runtime type dispatch.

Check names, syntax, kinds and parameter-independent errors at declaration.
Check dependent operations, instantiated layouts, contracts and all body
paths after substitution, including dormant paths. Diagnose failures at
the demanding application with the defining use and substitution chain.
A generic declaration in isolation makes no claim that every possible
argument supports its operations.

Canonicalise instances by definition revision, normalised argument tuple
and applicable constraints. Include constrained quantity obligations when
reusing checks. Share equivalent specialisations. Recursive calls can
reference an in-progress signature of the same instance. Reject a
recursive chain returning to a declaration with changed arguments on
that chain, an infinite layout or an alias cycle. Enforce the compilation
resource limit independently of F2 execution limits. Generated code may
share a representation only when type, evidence and fault semantics agree.

## T5. Affine points

`point Position: vector<Distance, World>;` declares a nominal coordinate
system. A point's identity is its qualified declaration and ordered
generic arguments. An alias preserves that identity. Its displacement
is an ordered numerical scalar quantity or a column vector of such
quantities of known size. See [position.mr](examples/position.mr).

`origin` denotes the zero of the expected point type. An ordinary
binding of this name takes precedence. Write `origin<Position>` when
the context supplies no unique type. Calling an origin or constructing
a point from a bare numeric value is invalid. The layout and units of
a coordinate are those of its displacement.

For points `p` and `q` of one type and a matching displacement `d`,
`p - q` gives a displacement. Each of `p + d`, `d + p` and `p - d`
gives a point of the same type. Check arithmetic in the displacement
domain. Equality requires the same point type. Ordering additionally
requires a scalar displacement. Reject all other point arithmetic,
including scaling, adding points and subtracting across origins.

## T6 Uniform time

An integer followed by a duration unit denotes an exact rational count
of seconds. Both singular and plural spellings are valid for nanoseconds,
microseconds, milliseconds, seconds, minutes and hours. A minute denotes
60 seconds and an hour denotes 3600 seconds. The sign is a unary operator.
Ordinary division expresses fractions such as `1 second / 60`.

The compiler resolves these literals to the measure of `std.time.Second`
even without an import. A locally declared unit with the same spelling
retains a distinct identity. Import `std.time` to name `Duration` and
`Instant`. The latter is a point with `Duration` displacement on a uniform
timeline. Its physical origin is 1970-01-01 00:00:00 TAI. A civil day
or month is not a fixed duration. Scheduling requires exact conversion
to the execution grid.

## Ordered maps and sets

Import `std.collections` to use `Map<K, V>`, `Set<K>`, `entries` and
`members`. Start with `Map<Side, int>.empty()` or `Set<int>.empty()`.
The [fill aggregation example](../../examples/empirical/grouping.mr)
sums three fills by side. Run it with
`millrace eval examples/empirical/grouping.mr by_side`.

| Operation | Result |
| --- | --- |
| `table.insert(item, value)` | Map with that binding |
| `values.insert(item)` | Set containing the item |
| `table.get(item)` | Nullable value, absent for a missing item |
| `contains(item)` | Membership, including a key bound to an absent value |
| `contains_many(items)` | Sequence of Boolean results in input order, including repeated and absent keys |
| `remove(item)` | New collection without that key, unchanged if missing |
| `count()` | Number of distinct keys |
| `key_at(index)`, `value_at(index)` | Key or map value at a zero-based rank. Reject an invalid rank |
| `entries(table)`, `members(values)` | Immutable iterator of records with `item` and `value`, or of the set's members |

Each operation leaves its receiver unchanged. Replacement keeps the original
key and position. Removal and reinsertion appends the key. An absent value
and a missing item both return `none` from `get` for a nullable value type.
Use `contains` to distinguish them. Iteration and equality observe insertion
order. JSON preserves that order as an array of pairs for a map or an
array of keys for a set. Dataset paths include the rank and `key` or `value`.

Check keys at specialisation. Use exact equality for scalars, points, enums
and their aggregates, including nullable keys. Check record fields
recursively. Include shape and logical components in array keys even for
transposed storage. Both signs of floating zero compare equal. Nonfinite
components fail. Callables, views, iterators and collections cannot be keys.
Warning MR-W004 flags floating and complex insertions in checked
procedures, except direct literals and explicit grid rounding. It leaves
the result unchanged. Never group using an implicit tolerance. Choose a measurement
grid for approximate observations.

A compressed radix index maps each hash to insertion positions. Compare
complete keys even after a hash match. A second index maintains the
insertion positions and subtree counts. A lookup or update traverses at
most 16 branches per index plus the cost of the key and any collisions.
Only the changed paths need copying. Dropping the last version releases
unreachable branches. Neither iteration order nor exported identity
depends on the hash implementation.
