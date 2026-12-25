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
| `program`, `path`, `import`, `declaration`, `identity`, `constant` | [L2–L5](source.md#l2-modules-and-external-names), V1, R1 |
| `type`, `signature-list`, `signature-item` | [V1](values.md#v1-type-formation), F1 |
| `parameters`, `parameter`, `function`, `predicate`, `arguments`, `argument` | [F1](functions.md#f1-signatures-and-calls) |
| `contracts`, `obligation`, `guarded`, `premise`, `metadata`, `category` | [F3–F5](functions.md#f3-premise-declarations) |
| `model`, `member`, `port`, `definition`, `output`, `instance` | [M1–M2](models.md#m1-model-interfaces) |
| `block`, `statement`, `local`, `assignment`, `branch`, `loop`, `range-op` | [F2](functions.md#f2-procedural-bodies), R3 |
| `expression`, `disjunction`, `conjunction`, `comparison`, `sum`, `product`, `unary`, `postfix`, `primary`, `expressions` | [V2–V5](values.md#v2-literals-and-inference), L3, F1, F4, R4 |
| `scenario`, `background`, `binding`, `study`, `study-item`, `domain`, `intervention`, `arm`, `request` | [R1–R7](studies.md#r1-background-and-binding) |
| `event`, `field`, `state`, `driver`, `duration`, `mechanism`, `mechanism-item`, `effect`, `posting` | [M1–M6](models.md#m1-model-interfaces) |

## Formation and evaluation

```mr
module controls.values;
currency SEK;
const fraction: rational = 1 / 480;
const cash: Money<SEK> = 100_000;
const unit: complex<rational> = cartesian(0.0, 1.0);
const square: rational = real_part(unit * unit);
const guarded: bool = true || (1 / 0 > 0);
const order: int = 9 - 2 * 3 - 1;
```

V1–V5 require `1/480`, 10,000,000 minor units, `(0,1)`, `-1`,
`true` and `2` respectively. Replace `true` with `false` to demand the
division and reject the constant. Reject `unit < unit` in either branch.
Changing the currency scale to zero gives 100,000 minor units.

```mr
module controls.units;
currency SEK;
currency EUR;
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

## Independent obligations

```mr
module controls.contracts;
model M {
    in x: int;
    in enabled: bool;
    premise Positive = x > 0;
    out raw: int = x;
    out guarded: int = x when(enabled) { requires(Positive) };
    out strict: int = x static requires(Positive);
    out reciprocal: rational = if enabled then 1 / x else 0;
    out checked: int = x ensures(result >= 0);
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
