# Edition 1 conformance cases

[Specification](README.md) · [Grammar check](check.py) · [Syntax failures](invalid.txt)

These are required observable outcomes for implementations. Each `mr`
block is a separate, syntactically valid source unit. Use one instance,
the indicated roots and sufficient resources unless a case says otherwise.
A semantic rejection must survive a successful parse. Apply the same cases
to equivalent builder input. The documentation checker tests syntax only.

## Production index

Every production has one entry point into the semantic rules. Follow the
referenced chapters for interacting rules, including S4–S5 on outcomes.

| Productions | Rules |
| --- | --- |
| `source`, `trivia`, `spacing`, `space`, `tab`, `line-end`, `comment`, `comment-char` | [L1](source.md#l1-source-and-token-selection) |
| `token`, `word`, `letter`, `digit`, `digits`, `clock`, `integer`, `decimal`, `string`, `string-char`, `escape`, `symbol` | L1, V2, M3 |
| `program`, `path`, `module-import`, `selection`, `import`, `declaration`, `constant` | [L2–L5](source.md#l2-modules-and-external-names), V1, R1 |
| `method`, `lambda` | [F1](functions.md#f1-signatures-and-calls) |
| `enumeration`, `match`, `case` | [T1](types.md#t1-type-identity), [F2](functions.md#f2-procedural-bodies) |
| `alias`, `nominal`, `opaque`, `invariants` | [L2](source.md#l2-modules-and-external-names), [T1–T3](types.md), Q2 |
| `generics`, `generic`, `type-args`, `type-arg` | [T4](types.md#t4-generics), A1 |
| `dimension`, `measure`, `quantity`, `unit-product`, `unit-factor`, `unit-power` | [Q1–Q4](quantities.md) |
| `text-constant`, `text-reference` | [L6](source.md#l6-compile-time-text) |
| `dataset`, `data-role`, `mapping`, `column-map`, `data-source` | [E1](empirical.md#e1-schemas-and-mappings) |
| `research-sample`, `partition` | [E3](empirical.md#e3-research-samples) |
| `point` | [T5](types.md#t5-affine-points) |
| `coordinate-space` | [A1–A2](arrays.md) |
| `type`, `signature-list`, `signature-item` | [V1](values.md#v1-type-formation), F1 |
| `innovations`, `innovation` | [F6](functions.md#f6-innovation-bindings) |
| `parameters`, `parameter`, `function`, `predicate`, `arguments`, `argument` | [F1](functions.md#f1-signatures-and-calls) |
| `contracts`, `obligation`, `guarded`, `premise`, `metadata`, `category` | [F3–F5](functions.md#f3-premise-declarations) |
| `model`, `member`, `port`, `definition`, `output`, `instance` | [M1–M2](models.md#m1-model-interfaces) |
| `block`, `statement`, `local`, `assignment`, `assign-op`, `branch`, `loop`, `range-op` | [F2](functions.md#f2-procedural-bodies), R3 |
| `expression`, `disjunction`, `conjunction`, `comparison`, `sum`, `product`, `unary`, `power`, `postfix`, `primary`, `expressions` | [V2–V6](values.md#v2-literals-and-inference), L3, F1, F4, R4, [A1–A5](arrays.md), [S6–S9](solve.md) |
| `expt-item` | [D1–D5](deployments.md) |
| `scenario`, `background`, `binding`, `study`, `study-item`, `domain`, `intervention`, `arm`, `request` | [R1–R7](studies.md#r1-background-and-binding) |
| `body`, `action` | [M8](models.md#m8-handlers-and-links) |
| `coupling` | [M9–M10](models.md#creation-samples) |
| `actor-type`, `actor-item`, `template` | [M7](models.md#m7-singleton-actors) |
| `event`, `field`, `state`, `driver`, `duration`, `mechanism`, `mechanism-item`, `effect`, `posting` | [M1–M6](models.md#m1-model-interfaces) |

## Formation and evaluation

```mr
module controls.values;
using std.finance;

unit SEK: Currency(2);
const fraction: rational = 1 / 480;
const cash: Money<SEK> = 100_000;
const imaginary: complex<rational> = cartesian(0.0, 1.0);
const square: rational = real_part(imaginary * imaginary);
const guarded: bool = true || (1 / 0 > 0);
const order: int = 9 - 2 * 3 - 1;
```

V1–V5 require `1/480`, 10,000,000 minor units, `(0,1)`, `-1`,
`true` and `2` respectively. Replace `true` with `false` to demand the
division and reject the constant. Reject `imaginary < imaginary` in either branch.
Changing the currency scale to zero gives 100,000 minor units.

```mr
module controls.units;
using std.finance;

unit SEK: Currency(2);
unit EUR: Currency(2);
model M {
    in a: Money<SEK>;
    in b: Money<EUR>;
    out value: Money<SEK> = a - b;
}
```

Reject subtraction under V3. Identify both incompatible operands. Changing
EUR to SEK at the input gives SEK 48 for 120 and 72, and SEK −5 for
67 and 72. Swapping the two declarations preserves both answers.

```mr
module controls.cycle;
model M {
    def a = if true then 1 else b;
    def b = a;
    out a: int;
}
```

Reject the structural cycle under L4. Replacing `def b = a;` with
`def b = 1;` gives 1. Removing `def a` instead leaves an invalid short
output. Repeating the declaration of b is a duplicate even at equal value.

```mr
module controls.calls;
func adjust(pos x: int, step: int = 1) -> int {
    let n = x;
    n += step;
    return n;
}
const a: int = adjust(2);
```

Reject immutable assignment. Adding `mut` yields 3. Then `adjust(2, 1)`
and `adjust(2, x = 1)` both fail F1. Removing the return fails F2.
The [algorithm program](examples/algorithms.mr) must yield 12 through
an indirect call and early return. A depth limit of one cannot evaluate
its nested call. A resource failure cannot count as a successful cap.

## Declarations and modules

The [finance interface](../../stdlib/std/finance.mr), [declarations](examples/declarations.mr)
and [portfolio](examples/portfolio.mr) form an import graph. The library
pins its opaque provider. Declare each module once in the test manifest.
The declarations program produces EUR 100, a checked interval and a
nominal cash flow. The portfolio produces SEK 80.

```mr
module controls.exports;
using research.portfolio;

export alias Forecast = research.portfolio.Likelihood;
const good: Forecast = Forecast(0.75);
```

`Forecast`, `Likelihood` and the original `Probability` share identity.
Reaching the same public name via two re-export paths to that identity
coalesces it. A different target with the same public name is an error.
A consumer importing only the portfolio cannot refer to `Probability`
by its original name or to its private holdings. Reject a private alias
leak, an import cycle, an alias cycle and an unimported qualified target.

```mr
module controls.invariants;
using research.declarations;

const bad: Probability = Probability(1.1);
```

Reject construction under T2. With a dynamic argument, fail on the
offending input before publishing the value. Replacing the initializer
with a plain `0.5` still fails nominal typing. `Probability(0.5).value`
is a rational. In the declarations example swap the interval bounds
to trigger its invariant, omit a field to trigger argument checking,
or instantiate `Interval<bool>` to reject ordering Booleans.

```mr
module controls.forgery;
using std.finance;

unit SEK: Currency(2);
const forged: Account<SEK> = Account<SEK>(1);
```

Reject the opaque constructor even with a valid numeric ledger ID.

```mr
module controls.units_power;
dim Distance;
unit Metre: Distance;
unit Foot: Distance;
qty Area = real[Metre ^ 2];
const side: real[Metre] = 3;
const area: Area = side ^ 2;
const width: real[Metre] = sqrt(area);
const ratio: real[Metre / Foot] = 0.3048;
```

Require area 9 and width 3 in their declared units. Reject a dimensioned
base raised to a runtime exponent, adding a foot to a metre, or treating
the conversion ratio as a dimensionless scalar. A unit expression
`Metre / Foot * Foot` normalises to `Metre`. A currency per squared
distance converts the currency scale exactly once.

In [diffusion](examples/diffusion.mr), require `dw` to have unit
`Year ^ (1 / 2)` and magnitude 0.75. Its product with `sigma` is
dimensionless. Reject `sigma * dt` as a replacement for that product.
Accept `Year ^ (2 / 4)` for the increment. Reject zero denominators,
decimal powers and a negative sign on the denominator.

## Operators and shapes

```mr
module controls.operators;
const a: int = 2 ^ 3 ^ 2;
const b: int = -2 ^ 2;
const c: int = (-2) ^ 2;
const d: rational = 2 ^ -3;
const x: vector<int, 2> = [2, 3];
const y: vector<int, 2> = [4, 5];
const inner: int = x' @ y;
const pairwise: vector<int, 2> = x * y;
const cross: matrix<int, 2, 2> = x @ y';
const entry: int = cross'[1, 0];
const squared: matrix<int, 2, 2> = cross ^ 2;
const contracted: matrix<int, 2, 2> = cross @ cross;
```

Require 512, −4, 4 and 1/8, then inner product 23, pairwise product
`[8, 15]`, outer product `[[8, 10], [12, 15]]` and entry 10.
The upper left entries of squared and contracted are 64 and 184.
For `z = [i]` with i the imaginary unit, `z' @ z` is −1 while
`adjoint(z) @ z` is 1. Reject a same-orientation vector contraction,
silent scalar addition, or indexing a vector by two coordinates.

```mr
module controls.shapes;
func multiply(pos a: matrix<real, ?, 2>, pos b: vector<real, ?>)
    -> vector<real, ?>
    = a @ b;
```

A two-element b yields one value per row. A dynamic length three fails
even with zero rows. Changing b's declared length to three makes this
a static error. In the portfolio, reversing the axis of only `held`
fails contraction even at equal lengths. `prices[0]` has unit SEK per
A. Indexing the same heterogeneous vector by a runtime integer fails.

In [algebra](examples/algebra.mr) infer N = 2 for the variance and
return 3. The explicit fit gives `[7/10, 7/10]` with residual
`[-2/5, 1/5]` and squared norm 1/5. Changing the first explicit extent
to three fails argument checking. A `matrix<real, 2, 3>` local cannot
store its own transpose. In `update` every assignment preserves shape
and domain. Failure of an operation leaves the old value intact.

## Linear system oracles

Each row specifies exact ordered component values. Columns of B are
independent right-hand sides. For a single column also test a vector
and require a vector result. Fractions in quotes denote exact values
in these test tables only. The [certificate checker](check_solutions.py)
checks rank, normal-equation residuals and minimum norm independently
of any factorisation chosen by a backend.

| Case | A | B | Rank | Required X |
| --- | --- | --- | --- | --- |
| Square | `[[2,0],[0,3]]` | `[[4],[9]]` | 2 | `[[2],[3]]` |
| Singular consistent | `[[1,1],[2,2]]` | `[[2],[4]]` | 1 | `[[1],[1]]` |
| Singular inconsistent | `[[1,1],[2,2]]` | `[[1],[3]]` | 1 | `[["7/10"],["7/10"]]` |
| Tall consistent | `[[1],[2],[3]]` | `[[2],[4],[6]]` | 1 | `[[2]]` |
| Tall inconsistent | `[[1],[1],[1]]` | `[[1],[2],[6]]` | 1 | `[[3]]` |
| Tall deficient | `[[1,2],[2,4],[0,0]]` | `[[1],[2],[5]]` | 1 | `[["1/5"],["2/5"]]` |
| Wide full row rank | `[[1,1,0],[0,0,1]]` | `[[4],[3]]` | 2 | `[[2],[2],[3]]` |
| Wide deficient | `[[1,1,0],[2,2,0]]` | `[[1],[3]]` | 1 | `[["7/10"],["7/10"],[0]]` |
| Zero matrix | `[[0,0],[0,0]]` | `[[3],[4]]` | 0 | `[[0],[0]]` |
| Multiple columns | `[[1,1],[2,2]]` | `[[2,1],[4,3]]` | 1 | `[[1,"7/10"],[1,"7/10"]]` |

- Reject `[2,0]` as a minimum-norm answer for the singular consistent
  row even though its residual is zero. Reject a zero solution for the
  singular inconsistent row. `inverse` must fail on both matrices.
- For complex A with single row `[1,i]` and b = 1, return the column
  `[1/2,−i/2]`. Plain transpose in the optimality test gives a wrong
  result. A zero-by-three system with an empty vector returns three
  zeros. A two-by-zero matrix with two right-hand sides returns a
  zero-by-two matrix.
- For real `diag(1, t)` let t be respectively 2⁻⁵², 2⁻⁵¹ and 2⁻⁵⁰.
  The cutoff is 2⁻⁵¹. Require effective ranks 1, 1 and 2. With b equal
  to `[1,t]` the reference answers are `[1,0]`, `[1,0]` and `[1,1]`.
  Only the first two produce rank-loss warnings. For exact rational
  inputs all three ranks are two. A solver unable to resolve the tie
  must fail explicitly.
- Reject mismatched equation labels, even if m agrees. A money vector
  divided on the left by a price matrix gives rational shares in the
  unknown axis. A non-finite result, an out-of-range exact answer or
  exhaustion before accuracy is established publishes no component.

```mr
module controls.complex_solve;

alias Z = complex<rational>;
const zero: Z = cartesian(0, 0);
const one: Z = cartesian(1, 0);
const i: Z = cartesian(0, 1);

const a: matrix<Z, 1, 2> = [[one, i]];
const b: vector<Z, 1> = [one];
const x: vector<Z, 2> = a \ b;
const r: int = rank(a);
const h: matrix<Z, 2, 1> = adjoint(a);
const g: matrix<Z, 1, 1> = inverse(a @ h);
```

Require r = 1, `h[1, 0] == -i` and real component 1/2 for
`g[0, 0]`. Substituting `a'` for `adjoint(a)` makes the matrix
passed to `inverse` singular. Replacing the first row with two
zeros yields rank zero and a zero minimum-norm solution when the
inverse is omitted.

## Independent obligations

```mr
module controls.contracts;
model M {
    in x: int;
    in enabled: bool;
    premise Positive = x > 0;
    out raw: int = x;
    out guarded: int
        when(enabled) { requires(Positive) }
        = x;
    out strict: int
        static requires(Positive)
        = x;
    out reciprocal: rational = if enabled then 1 / x else 0;
    out checked: int
        ensures(result >= 0)
        = x;
}
```

| Selection and binding | Required outcome |
| --- | --- |
| `raw` with x fixed at −1 | Return −1. No sibling obligations. |
| `guarded` with x fixed at zero | Fixed false guard succeeds. Fixed true guard rejects with `MR-C005`. A dynamic guard fails with `MR-R004` only on true. |
| `strict` with unconstrained x | Reject unproved static use with `MR-C004`. A positive fixed x succeeds. |
| `reciprocal` with x zero | False guard gives zero. Fixed active division fails with `MR-C006`. A dynamic active zero divisor gives `MR-R003`. |
| `checked` with dynamic values 1, −1 | The second result violates its postcondition. Publish neither row. |
| Add unguarded requirements `x > 1` and `x < 2` on the same dynamic int | Reject with `MR-C007`. No integer satisfies both. |
| Change the guard to `x` | Reject with `MR-C003` even when x is always zero. |
| Resolve `Positive` against a stale premise revision | Reject with `MR-C002` and identify both revisions. |

In every dynamic failure keep the previous committed batch intact. Retain
the failing use and row after changing vector width or execution order.

## Four roles for one proposition

```mr
module controls.roles;
model Venue {
    param open: bool;
    premise Available = open;
    out active: bool = open;
}
scenario Closed {
    model v: Venue;
    bind v.open = false;
}
expt Filter { using Closed; given v.Available; record v.active; }
query Support {
    using Closed;
    candidate v.Available;
    target v.active;
    find minimal supports;
}
hyp Claim { using Closed; expect v.Available; find counterexample; }
```

Filter reports an empty population. Support has no sufficient subset.
The singleton restriction is inconsistent and the empty subset admits a
closed venue. Claim returns the closed venue as a counterexample. Adding
`requires(v.Available)` to Filter rejects the selection with `MR-C005`
before filtering. Rebinding `v.open` inside Filter fails with `MR-C008`.

## Fund and time controls

For the [fund](examples/rebalancing.mr), let r be the return and l the
lot size. On successful evaluation, the adjustment in SEK is
`(100000 + 40000*r)*0.30 - 30000 = 12000*r`. For an open venue, positive
l and price 25, at least one lot is equivalent to `12000*r >= 25*l`.
The closed branch always buys zero. Retain the successful-evaluation
condition, including representability of intermediate arithmetic.

- `FirstBuyLot` yields the venue guard and `r >= l/480`. With insufficient
  derivation budget preserve the unresolved comparison and `MR-O001`.
- `LotSizeEffect` gives 48 in both arms, then one and zero lots and
  shares. The adjustment yields `MR-W001`. A replacement target
  `lot_size - lot_size` has a value path and yields `MR-W002`.
- `LargerLotsReduceDemand` admits `r = 1/200`. The adjustment is 60.
  Two lots become one but both arms buy two shares, refuting strict
  decrease. The case `r = 0` fails the filter.
- For `SufficientConditions` abbreviate the four candidates as V (venue
  available), P (positive shock), S (strong shock) and L (one share).
  The complete minimal sets are {V,S} and {V,P,L}. The table gives
  a falsifying case for each removal. Adding lot size 3 changes the
  complete answer to {V,S,L} and {V,P,L}. At `1/240` three shares cost
  75 and the adjustment is only 50.

| Set | Remove | Venue | r | l |
| --- | --- | --- | --- | --- |
| V,S | V | closed | 1/240 | 2 |
| V,S | S | open | 0 | 2 |
| V,P,L | V | closed | 1/480 | 1 |
| V,P,L | P | open | 0 | 1 |
| V,P,L | L | open | 1/480 | 2 |

For [events](examples/events.mr), route a successful payment at 15:59
to Audit as a receipt at 16:00 batch zero and deliver its separate
observation at 16:01. The 16:00 check reads count zero, records true
and commits count one. The delayed payload is unavailable at 16:00.
Two receipts in that batch conflict on count and leave it at zero.
Insufficient funding under the default policy gives a refusal and no
posting. A malformed amount fails the batch. Replaying a checkpoint
before the payment must reproduce these outcomes and any requested
Shock draw under the same run contract.
