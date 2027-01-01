# Millrace language design and syntax

**Guide to [Millrace Edition 1](../language/README.md).** In Millrace you
can define a model, express an algorithm and specify a research question
in the same language. The specification defines the grammar and semantics.
The Rust API runs today. The [implementation boundary](#implementation-boundary)
tracks which features still require compiler or runtime work.

The [implementation roadmap](../contributing/roadmap.md) tracks the full scope. M4
covers written programs and the compiler, M5–M7 cover state, time and
interacting economies, and M8 extends the initial research operations.
The [compiler contract](architecture.md#two-lowering-stages) specifies
how all frontends reach the same validated model definitions.

[Declaration structure](#declaration-structure) · [Names and types](#names-and-types) ·
[Models](#models-and-quantities) · [Contracts](#premises-and-contracts) ·
[Functions](#functions-and-predicates) · [Research](#scenarios-and-research) ·
[Time and effects](#time-state-and-effects) · [Complete program](#a-complete-research-program) ·
[Edition 1 decisions](#edition-1-decisions)

## Declaration structure

**The signature identifies an entity and its interface. Contract clauses
express obligations. The body describes the entity, its behaviour or the
investigation to perform.** Apply this rule to each declaration, including
an output inside a model.

```text
func remaining(capacity: int, used: int) -> int
    requires(used >= 0, used <= capacity)
    ensures(result >= 0)
    = capacity - used;
```

Here the first line gives the name, arguments and result type. The caller
must supply a valid pair. On successful return the function must produce
a nonnegative value. The final line defines how to compute it.

| Question | Where it belongs | Example |
| --- | --- | --- |
| What is this entity and how can I invoke it? | Signature | `func square(pos x: int) -> int` |
| What must hold for this use to be valid? | Precondition | `requires(price > 0)` |
| What must successful completion guarantee? | Postcondition | `ensures(result >= 0)` |
| What exists inside this scope? | Declaration in the body | `param weight: rational;` |
| How is it determined? | Definition in the body | `def cost = price * size;` |
| What value is supplied? | Binding in the body | `bind fund.weight = 0.30;` |
| Which cases are being studied? | Restriction in the body | `given fund.venue_open;` |
| What is being tested or requested? | Proposition or request in the body | `expect fund.buy_lots > 0;` or `record fund.buy_lots;` |

A declaration introduces a name or role. A definition gives it meaning.
`def` does both. A binding supplies a value to an existing input. A
function's parameters belong in its signature because a caller supplies
arguments at a call site. A model's ports, parameters and outputs describe
its economic structure and belong inside the model.

**Placement test.** If the condition fails, has the caller or implementation
broken a promise? Put that promise in a contract clause. If failure excludes
a case or yields a research finding, put the condition in the body. An
invalid binding can still cause a compiler error. The binding supplies the
value and the violated rule explains why it is invalid.

### Reading a declaration

Read from the signature through any obligations to the definition, body
or terminator. For a multiline declaration, align the leading `=` with the
contract clauses. This keeps the obligations in the same place whether
the reader is looking at a type, a quantity, a function or an output.

```text
qty Count
    requires(value > 0)
    = int;

model Inventory
{
    in stock: int;

    out available: int
        requires(stock >= 0)
        ensures(result >= 0)
        = stock;
}
```

An experiment that requires an open venue can draw its inputs from a
scenario declared elsewhere.

```text
expt OpenVenue
    requires(fund.VenueAvailable)
{
    using ReferenceFund;

    bind fund.venue_open = true;
    bind fund.return_a = 0.004;
    bind fund.lot_size = 1;

    record fund.buy_shares;
}
```

Changing the first binding to `false` conflicts with the header. Moving
`using` to the end of the body preserves the experiment. The same
distinction applies to the enclosing declarations below.

| Declaration | What follows the signature |
| --- | --- |
| `model Name`, `scenario Name`, `expt Name`, `query Name`, `hyp Name` | Applicable preconditions and postconditions, then a declarative block. The domain, target and study requests go inside the block. |
| `out name: Type` | Optional source definition, applicable contracts, then `;`. The output is the contract's subject. |
| `func name(parameters) -> Type` | Optional contracts, then `= expression;` or an ordered block. |
| `predicate name(parameters)` | A Boolean definition written `= expression;`. |
| `event Name`, `mechanism Name` | A payload block or a block describing triggers and proposed effects. |

### Four kinds of order

| Order | What determines it | Consequence |
| --- | --- | --- |
| Declaration | Names and scope | A definition or header may refer to a later declaration. Moving `record` above `bind` changes no result. |
| Evaluation | Dependencies and active guards | Compute only the selected branch. A shared definition can feed several outputs. |
| Economic time | Occurrences, deliveries, logical batches and explicit priority | Moving a payment lower in a file cannot delay settlement. |
| Procedural | Statements and control flow inside a block-bodied `func` | Reordering two assignments can change the result. |

Resolve a declarative scope as a whole, including premises used by its
header. Reject conflicting declarations and duplicate bindings. There is
no implicit override. Preserve operand order, argument positions and the
identity of every use. Declaration independence gives no permission to
reassociate arithmetic or change the first failure on an evaluated path.

## Names and types

The spelling follows Bray's declaration style. Use case-sensitive names,
qualified paths separated by `.`, `name: Type`, angle brackets for type
arguments, parentheses for calls and braces for scopes. Examples use
`PascalCase` for named models, premises and studies, and `snake_case` for
values and functions. Use `//` for comments and `///` for documentation.
Multiline lists allow a trailing comma. Terminate simple declarations and
expression bodies with `;`. A closing declaration block needs no terminator.

```text
module research.portfolios;

using std.finance;

unit SEK: Currency(2);
unit EquityB: Instrument;
```

| Form | Meaning |
| --- | --- |
| `module research.portfolios;` | Name the enclosing module. |
| `using std.finance;` | Bring a module's direct exports into scope. |
| `unit SEK: Currency(2);` | Introduce a currency identity. |
| `unit EquityB: Instrument;` | Introduce an instrument identity. |
| `const default_limit: int = 10;` | Give a fixed compile-time value a name. |
| `@revision(2)` and `@origin("Fund mandate")` | Attach metadata to the following declaration. Preserve revision and provenance through imports and generated source. |

An import does not create another copy of a model. A local instance has
its own bindings and state while retaining the identity of its definition.

### Imports and aliases

```text
module finance;

using finance.derivatives.Option;
export using finance.instruments.{Equity, Bond};

export alias EquityOption = finance.derivatives.Option;
```

Read an alias from the left to find its local or public name. An alias
retains the original identity. `export using finance.instruments;` would
forward the whole public interface and its module namespace. Importing
a module privately and then publishing just an alias keeps the original
name private here. [L2](../language/source.md#l2-modules-and-external-names)
defines repeated routes, collisions and cycles.

### User-defined types

```text
alias Return = rational;

type Probability
    requires(value >= 0, value <= 1)
    = rational;

type Interval<T>
    requires(lower <= upper)
{
    lower: T;
    upper: T;
}

const p: Probability = Probability(0.75);
const range: Interval<int> = Interval { lower = 1, upper = 3 };
```

`Return` and `rational` are interchangeable. `Probability` is distinct.
Read its checked value through `p.value`. Records have named fields,
construction checks and immutable values. `opaque type Handle;` delegates
issuance to a provider. Events additionally give payloads a nominal
delivery type. See [T1–T4](../language/types.md).

### Values and units

| Edition 1 syntax | Meaning |
| --- | --- |
| `bool` | `true` or `false` |
| `int`, `rational` | Integer or exact fraction, subject to the [numerical limits](expressions.md#numerical-semantics) |
| `real`, `complex` | Binary64 real and complex values. Use `complex<rational>` for exact components. |
| `Money<SEK>`, `Price<SEK, EquityB>` | An amount of money and a price per share of a particular asset |
| `Shares<EquityB>`, `Lots<EquityB>` | Quantities in shares and lots |
| `SharesPerLot<EquityB>`, `CostPerLot<SEK, EquityB>` | The conversion between lots and shares and the monetary cost of a lot |
| `[real]`, `func(pos x: real) -> real` | Sequence and callable types for algorithms |

The [standard finance module](../../stdlib/std/finance.mr) defines
the economic vocabulary. User modules can declare their own.

```text
dim Energy;
unit MWh: Energy;

qty ElectricityPrice<C: Currency> = rational[C / MWh];
qty Electricity = rational[MWh];
```

Economic unit and numerical domain are independent. Money divided by cost
per lot gives a possibly fractional number of lots. `floor` gives whole
lots. Multiplying those by shares per lot gives whole shares of the same
asset. Mixing currencies or instruments requires an explicit compatible
conversion. A bare `rational` denotes a dimensionless quantity.

Write rational powers in parentheses inside a unit expression.
In the [diffusion example](../language/examples/diffusion.mr),
`sqrt(dt)` carries `Year ^ (1 / 2)`. Multiplying by volatility in
`Year ^ (-1 / 2)` cancels the time unit. The compiler reduces these
powers exactly. See [Q1–Q3](../language/quantities.md) for the rules
on powers, literal scaling and roots.

**Literal conventions for the examples.** Read `0.40` as exactly `2 / 5` in
a rational context and `1 / 480` as exact division. Underscores separate
digits. A binding supplies the expected unit to a numeric literal.
`bind fund.wealth = 100_000;` means SEK 100,000 here. The corresponding
[Rust fixture](../fixtures/rebalance.csv) stores 10,000,000 öre. Similarly
the price literal `25` corresponds to 2,500 öre per share. Require an
unambiguous type and a representable conversion. Unit inference never
changes the unit of an already typed value.

### Expressions

```text
def cost: CostPerLot<SEK, EquityB> = price_b * lot_size;
def purchase = max(adjustment_b, 0);
def lots = if venue_open then floor(purchase / cost) else 0;
```

Use `+`, `-`, `*`, `/` and parentheses for arithmetic, `==`, `!=`, `<`,
`<=`, `>`, `>=` for comparisons and `!`, `&&`, `||` for Boolean operations.
Postfix transpose binds most tightly. Powers associate to the right,
above prefix negation. Multiplication, division, `@` and `\` share one
level above addition and subtraction. Both levels group left to right.
Preserve short-circuit evaluation of `&&` and `||`.
Use `=` in definitions, bindings and named arguments. Only a mutable
local in procedural code can be reassigned. `if condition then a else b`
is a value expression. Both alternatives must type check. Evaluate only
the selected alternative. A guarded expression cannot suppress an
independent, unconditional input requirement.

A definition is directional. `def y = 2 * x + 1;` derives `y` from `x`.
`premise Match = y == 2 * x + 1;` compares two available values. Neither
asks a solver to infer missing values. Reject instantaneous definition
cycles. A future joint clearing problem needs explicit unknowns and
solution semantics.

### Native linear algebra

```text
func variance<const N: int>(
    weights: vector<real, N>,
    covariance: matrix<real, N, N>,
) -> real
    = weights' @ covariance @ weights;

func fit<const M: int, const N: int>(
    design: matrix<real, M, N>,
    data: vector<real, M>,
) -> vector<real, N>
    = design \ data;
```

`'` transposes without conjugation. `adjoint(A)` conjugates too. Use
`A * B` for element-wise products and `A @ B` for contraction. `A ^ 2`
squares entries. `matrix_power(A, 2)` computes the matrix square. A `?`
extent is dynamic. Ordered labels prevent mismatched portfolios from
passing a length check. See [arrays](../language/arrays.md).

`design \ data` returns the minimum-norm least-squares fit, including
for singular systems. The [solve rules](../language/solve.md) define
rank, accuracy and reporting. Check consistency explicitly when a
least-squares fit would be unacceptable.

## Models and quantities

```text
model Adjustment
{
    in target_b: Money<SEK>;
    in current_b: Money<SEK>;

    out adjustment: Money<SEK>;

    def adjustment = target_b - current_b;
}
```

This is the first [frontend acceptance case](language.md#acceptance-checks).
The output references a later definition. For target and current values
of SEK 120 and SEK 72 the result is SEK 48. Changing either operand to
EUR must locate both operands in the diagnostic.

| Model body form | Meaning |
| --- | --- |
| `in wealth: Money<SEK>;` | A value supplied to an evaluation, such as opening wealth. |
| `param weight: rational = 0.30;` | A configurable property with an optional default. Omit the initializer to require a binding when used. |
| `obs price_b: Price<SEK, EquityB>;` | Information the participant may read from an authorised source at the decision point. |
| `state inventory: Shares<EquityB> = 0;` | Persistent state with an owner and an initial value. See [effects](#time-state-and-effects). |
| `def gain = wealth * rate;` | A single immutable relationship with inferred type. An optional annotation follows the name. |
| `out gain: Money<SEK>;` | Expose the existing definition as a result with its own identity. |
| `out reported_gain: Money<SEK> = gain;` | Expose another use of the same definition under a distinct result name. |
| `model fund: RebalancingFund;` | Instantiate a model in a containing scope, for example a scenario. |

The shorthand `out gain` declares a result use and resolves the value
named `gain`. It creates no self-reference. A requirement on one result
does not silently restrict another result sharing its calculation. A
model requirement applies to every selected use of that model. A
parameter's role alone does not determine whether its binding is fixed
or can vary in an experiment.

## Premises and contracts

```text
@origin("Investment mandate")
@revision(2)
behavioural premise NoLeverage = weight_a + weight_b <= 1;

institutional premise ValidPrice = price_b > 0;
premise VenueAvailable = venue_open;
```

A `premise` gives a proposition an identity. Declaring it does not
establish its truth. The category modifiers are `initial`,
`behavioural`, `scenario`, `institutional` and `observation`. Keep the
statement, scope, revision, origin and rationale attached to the
[assumption catalogue](assumptions.md). The catalogue also represents
bindings. A binding such as a venue rule need not be encoded as an
equality predicate.

```text
out submitted_lots: Lots<EquityB>
    static requires(ValidLotSize)
    when(venue_open)
    {
        requires(ValidPrice)
    }
    ensures(result >= 0);
```

Clauses follow the signature and precede the body or final terminator.
A comma-separated list inside `requires` or `ensures` means all listed
conditions hold. Multiple clauses are cumulative. Preserve each use
separately so an error can point to the promise and its conflicting value.

| Clause | Obligation |
| --- | --- |
| `requires(P)` | Reject a known violation at compilation. Discharge a proof when possible. Otherwise retain a permitted runtime check or reject the selection if enforcement is impossible. |
| `static requires(P)` | Establish every applicable use at compilation. An unresolved mandatory proof rejects the selection. |
| `ensures(P)` | Guarantee `P` on successful completion. In a function or output contract, `result` denotes its returned or exposed value. |
| `when(G) { requires(P) }` | Apply the enclosed obligation only when `G` holds. Keep a dynamic check on its active path. |

A failed mandatory check prevents publication of dependent results and
effects. A routine cannot justify its own guarantee by assuming it.
Only established guarantees can support further deductions. The
[diagnostic rules](language.md#diagnostic-outcomes) distinguish a failed
obligation from a research question left open.

### One proposition in four roles

| Use of `VenueAvailable` | When the venue is closed |
| --- | --- |
| `requires(VenueAvailable)` | The selected use fails its precondition. |
| `given fund.VenueAvailable;` | Exclude this case. Report an empty domain if nothing remains. |
| `candidate fund.VenueAvailable;` | Test the premise as a possible restriction. Keep other candidate sets available. |
| `expect fund.VenueAvailable;` | An eligible closed case is a counterexample. The investigation can succeed. |

`bind fund.venue_open = true;` supplies a fact. `requires(fund.venue_open)`
demands evidence for that fact. Neither a requested conclusion nor an
unproved candidate may become evidence for itself.

## Functions and predicates

A `predicate` names a reusable Boolean test. Applying it in a requirement
gives that particular call an obligation. A `func` has one signature and
contract convention, with a choice of expression or procedural body.

```text
predicate within(pos x: int, lower: int, upper: int) =
    x >= lower && x <= upper;

func square(pos x: int) -> int
    ensures(result >= 0)
    = x * x;

func sum_squares(pos values: [int]) -> int
    ensures(result >= 0)
{
    let mut total: int = 0;

    for value in values
    {
        let term = square(value);
        total += term;
    }

    return total;
}
```

- Name arguments by default, as in `within(3, lower = 0, upper = 10)`.
  An initial sequence of `pos` parameters also accepts positional arguments.
  A default follows the type, as in `limit: int = 10`.
- `= expression;` gives the result directly. A block executes statements in
  order. The caller uses the same syntax for both. Checked overflow in
  `square` still fails evaluation before a result can be used.
- `let x = value;` introduces an immutable local. `let mut x: int = 0;`
  permits local assignment, for example `x = x + 1;` or `x += 1;`.
  `if condition { return x; }` branches. `for i in 0..n { ... }` iterates
  over a half-open range. `return expression;` finishes the call.
- Higher-order functions may take an explicit callable, for example
  `func apply(f: func(pos x: int) -> int, x: int) -> int = f(x);`.
  Function arguments carry their dependencies and effect restrictions.

Both forms are **observationally pure**. Local mutation and temporary
storage are allowed. A function cannot mutate economic state, inspect
undeclared information, perform I/O, read a wall clock or draw implicit
randomness. Pass observations and realised draws explicitly. A mechanism
with the appropriate authority proposes economic effects.

The analyser may use the definition, verified contracts or only the
declared dependencies and numerical result. An unsupported symbolic
step stays open. Do not equate sampled agreement with proof. Preserve
call identities and share definitions instead of requiring full inlining.

## Scenarios and research

```text
scenario Reference
{
    model fund: RebalancingFund;
    bind fund.wealth = 100_000;
    bind fund.weight_a = 0.40;
    bind fund.weight_b = 0.30;
    bind fund.net_flow = 0;
    bind fund.price_b = 25;
    bind fund.return_b = 0;
}

expt AccessEffect
{
    using Reference;

    bind fund.return_a = 0.004;
    bind fund.lot_size = 1;

    intervene fund.venue_open
    {
        baseline = true;
        treatment = false;
    }

    record fund.buy_lots;
    explain difference;
}
```

With the [fund below](#a-complete-research-program), the baseline submits
one lot and the treatment submits none. A scenario may be partial.
A concrete run must supply all required values before
execution. A symbolic query can leave declared unknowns in its result.

| Declaration | Body describes |
| --- | --- |
| `scenario Name { ... }` | Instances and reusable background bindings. |
| `expt Name { ... }` | A controlled comparison, its background, interventions and requested evidence. |
| `query Name { ... }` | A target and an analytical operation, such as a threshold or sufficient premise search. |
| `hyp Name { ... }` | A falsifiable proposition, its domain and how to investigate it. |

### Body declarations and requests

| Syntax | Meaning |
| --- | --- |
| `using Reference;` | Include the scenario's instances and bindings. Preserve their origins. |
| `bind fund.return_a = 0.004;` | Supply one value shared by both arms. Reject duplicate or conflicting explicit bindings, including inherited ones. |
| `domain fund.return_a in 0..=0.01;` | Restrict admissible values to a closed interval. This specifies no sampling grid. |
| `domain fund.lot_size in { 1, 2 };` | Enumerate admissible values. |
| `intervene fund.lot_size { baseline = 1; treatment = 2; }` | Compare alternatives under the same background. Reject a conflicting fixed assignment or an inaccessible target. |
| `record fund.buy_lots;` | Request authorised evidence for each arm. `obs` governs what the participant can see. `record` cannot grant access. |
| `given baseline.fund.buy_lots > 0;` | Keep only eligible cases. In a paired study the filter selects whole pairs. |
| `target fund.buy_lots >= 1;` | State the condition to analyse. |
| `derive fund.return_a;` | Derive the target's condition with respect to the indicated quantity. Preserve guards and unresolved terms. |
| `candidate PositiveShock;` | Offer one named premise for a support search. Repeat for independent candidates. |
| `find minimal supports;` | Find sufficient sets for which no proper subset suffices. Require a nonempty admissible domain. |
| `expect treatment.fund.buy_lots < baseline.fund.buy_lots;` | State the hypothesis to test. |
| `find counterexample;` | Seek an admissible witness that violates the expectation. |
| `prove;` | Request a proof over the stated domain. Return an open obligation if the evidence is insufficient. |
| `explain difference;` | Trace a difference back to the intervention and the first affected decision. |
| `explain derivation;` | Retain the steps and premises leading to an analytical result. |
| `explain counterexamples;` | Show witnesses, including failures after removing individual premises from a minimal support. |

An intervention describes two alternatives at the same decision point.
A rule that changes over time needs an event. The engine may evaluate
independent arms in either order under the same replay contract. A failed
arm cannot yield a valid comparison. Distinguish an exhausted search
budget, an empty domain and a completed proof. Preserve the unexplored
frontier where the search supports resumption.

## Time, state and effects

The [model and event rules](../language/models.md) apply the same placement
rule to stateful systems. The current ledger and schedule implement a
narrower set of operations.

```text
event Payment
{
    payer: Account<SEK>;
    payee: Account<SEK>;
    amount: Money<SEK>;
}

mechanism Settlement
{
    on payment: Payment;

    transfer(
        from = payment.payer,
        to = payment.payee,
        amount = payment.amount,
    );
}
```

The event declares a payload. `on` selects a delivery that triggers a
mechanism. The body proposes a transfer. The ledger validates authority,
funding and competing requests before any economic commit. A contractual
refusal, such as an unfunded request under a refusal policy, is an
economic outcome. Turning that policy into a `requires` clause would
incorrectly reject the scenario under study.

| Body form | Responsibility |
| --- | --- |
| `state balance: Money<SEK> = 0;` | Give a mechanism ownership of persistent state and specify its initial value. |
| `obs settlement: Payment from ClearingHouse delay 2 minutes;` | Deliver information to an authorised recipient after the occurrence. |
| `at 16:00 { check liquidity; }` | Schedule a check on the model's clock. Same-instant priorities and batch boundaries must be explicit. |
| `driver innovation: UniformOpen(0, 1);` | Name an explicit random source. The runtime manages driver identity and replay. A distribution alone cannot specify dependence between drivers. |

At a logical instant, calculations read the permitted pre-batch snapshot.
A transfer in that same batch cannot fund a check that reads the earlier
balance. A payment at 15:59 and its disclosure at 16:02 are distinct facts.
Follow the [economic graph](graph.md), [execution rules](execution.md)
and [framework axioms](axioms.md) for scheduling, information locality,
conflicts, accounting and replay.

## A complete research program

The following [rebalancing.mr](../language/examples/rebalancing.mr) describes a fund, a shared
scenario and four investigations. The program asks when a shock to A
causes the fund to submit a buy order for B. It makes no claim about
fills. The [Rust model](../../crates/millrace/examples/rebalance/fund.rs)
is the executable reference for the decision.

```text
module research.rebalancing;

using std.finance;

unit SEK: Currency(2);
unit EquityA: Instrument;
unit EquityB: Instrument;

predicate valid_return(pos r: rational) = r > -1;

model RebalancingFund
    requires(PositiveWealth, NoLeverage, ValidReturn)
{
    in wealth: Money<SEK>;
    in net_flow: Money<SEK>;

    param weight_a: rational;
    param weight_b: rational;
    param lot_size: SharesPerLot<EquityB>;

    obs return_a: rational;
    obs return_b: rational;
    obs price_b: Price<SEK, EquityB>;
    obs venue_open: bool;

    initial premise PositiveWealth = wealth > 0;

    @origin("Fund mandate")
    @revision(1)
    behavioural premise NoLeverage = weight_a + weight_b <= 1;

    scenario premise ValidReturn = valid_return(return_a);
    institutional premise VenueAvailable = venue_open;
    institutional premise ValidLotSize = lot_size > 0;
    premise ValidPrice = price_b > 0;

    // Start with the relationship of interest.
    def adjustment_b = target_b - current_b;
    def target_b = marked_wealth * weight_b;
    def current_b = initial_b + gain_b;

    def initial_a = wealth * weight_a;
    def initial_b = wealth * weight_b;
    def gain_a = initial_a * return_a;
    def gain_b = initial_b * return_b;
    def marked_wealth = wealth + gain_a + gain_b + net_flow;

    def purchase = max(0, adjustment_b);
    def lot_cost = price_b * lot_size;
    def whole_lots = floor(purchase / lot_cost);
    def buy_lots = if venue_open then whole_lots else 0;
    def buy_shares = buy_lots * lot_size;

    out adjustment_b: Money<SEK>;

    out buy_lots: Lots<EquityB>
        requires(ValidPrice, ValidLotSize)
        ensures(result >= 0);

    out buy_shares: Shares<EquityB>
        requires(ValidPrice, ValidLotSize)
        ensures(result >= 0);
}

scenario ReferenceFund
{
    model fund: RebalancingFund;

    bind fund.wealth = 100_000;
    bind fund.weight_a = 0.40;
    bind fund.weight_b = 0.30;
    bind fund.return_b = 0;
    bind fund.net_flow = 0;
    bind fund.price_b = 25;
}

query FirstBuyLot
{
    using ReferenceFund;

    target fund.buy_lots >= 1;
    derive fund.return_a;
    explain derivation;
}

query SufficientConditions
{
    using ReferenceFund;

    domain fund.return_a in 0..=0.01;
    domain fund.lot_size in { 1, 2 };
    domain fund.venue_open in { true, false };

    premise PositiveShock = fund.return_a >= 1 / 480;
    premise StrongShock = fund.return_a >= 1 / 240;
    premise SingleShareLot = fund.lot_size == 1;

    candidate fund.VenueAvailable;
    candidate PositiveShock;
    candidate StrongShock;
    candidate SingleShareLot;

    target fund.buy_lots >= 1;
    find minimal supports;
    explain counterexamples;
}

expt LotSizeEffect
{
    using ReferenceFund;

    bind fund.return_a = 0.004;
    bind fund.venue_open = true;

    intervene fund.lot_size
    {
        baseline = 1;
        treatment = 2;
    }

    record fund.adjustment_b;
    record fund.buy_lots;
    record fund.buy_shares;
    explain difference;
}

hyp LargerLotsReduceDemand
{
    using ReferenceFund;

    domain fund.return_a in 0..=0.01;
    bind fund.venue_open = true;

    intervene fund.lot_size
    {
        baseline = 1;
        treatment = 2;
    }

    given baseline.fund.buy_shares > 0;
    expect treatment.fund.buy_shares < baseline.fund.buy_shares;
    find counterexample;
}
```

### How to check the program

The scenario implies an adjustment of SEK `12_000 * return_a`. Each
share costs SEK 25. This gives independent checks for each study under
successful evaluation.

| Study | Expected evidence |
| --- | --- |
| `FirstBuyLot` | Venue open and `return_a >= lot_size / 480`. The free lot size and venue guard remain in the answer. |
| `SufficientConditions` | Two minimal supports. Venue access with `StrongShock` suffices. Venue access with `PositiveShock` and `SingleShareLot` also suffices. Removing any one member admits a failure. |
| `LotSizeEffect` | At 0.4%, both adjustments are SEK 48. A one-share lot costs SEK 25 and a two-share lot costs SEK 50. The order disappears. Recording the unaffected adjustment can also produce `MR-W001`. |
| `LargerLotsReduceDemand` | At 0.5%, SEK 60 buys two shares in either arm. Two lots become one. The strict hypothesis is false even though both runs succeed. |

Try three changes when comparing frontends. Reorder the `def` declarations
and move `record` above `intervene`. The answers must remain unchanged.
Admit three shares per lot and the first support fails at exactly `1 / 240`.
Finally bind weights of 80% and 50%. The fixed contradiction gives
`MR-C005`. The same violation arriving dynamically gives `MR-R004` before
publication. See the [complete diagnostic cases](../contributing/implementation.md#m3-diagnostic-acceptance-cases).

## Implementation boundary

The [language contract](language.md) and [architecture](architecture.md#ar02-one-language-many-frontends)
apply to every frontend. The table compares the Rust API with Edition 1.

| Area | Available through Rust after M3 | Further work for these examples |
| --- | --- | --- |
| Models and quantities | [Inputs, definitions and roots](../../crates/millrace-model-ir/src/model.rs), typed integer and rational quantities, booleans, SEK and EUR | Text parsing, binding, type syntax, declaration categories, defaults and source emission |
| Expressions | [Directed operations](../../crates/millrace-expression-ir/src/expression.rs), strict greater-than, lazy selection and separate constraint comparisons | Broader Boolean and comparison expressions, reusable predicates, both function bodies, sequence and higher-order types |
| Premises | [Revisioned bindings and constraints](assumptions.md), guarded requirements, static checks and candidates per result | Map textual roles to result uses, implement general postconditions and their evidence |
| Research | Guarded threshold derivation, bounded support search, single-intervention decision pairs and [research evidence](results.md) | Source-level scenarios, composed studies, general hypothesis search and proof requests |
| Time and effects | Fixed schedule, deliveries, checks, ledger settlement, notices and conditional advances | General state and effect declarations, user-defined event payloads, clocks and random drivers |

Lower textual declarations to the same semantic representation as
builder input. Retain the definition and every use, including a separate
identity for each output, premise use and intervention. Point diagnostics
at both conflicting source occurrences. Keep source maps and proof work
outside numerical execution. Reuse an immutable plan across compatible
runs, bound search and scratch costs, and retain only the evidence needed
for the requested analyses and mandatory replay. Follow the
[performance rules](performance.md) and [round-trip checks](language.md#acceptance-checks).

## Edition 1 decisions

| Design choice | Rule |
| --- | --- |
| Modules | Use braced models and explicit exports. Resolve imports, aliases and re-exports under [L2](../language/source.md#l2-modules-and-external-names). |
| Types | Use [nominal types, invariants and generics](../language/types.md) and [structural unit algebra](../language/quantities.md). |
| Arrays | Check [shape and axis identity](../language/arrays.md) before contraction or a [linear solve](../language/solve.md). |
| Ports | Keep `in`, `param` and `obs` distinct. Each has a separate source and lifetime under [M1](../language/models.md#m1-model-interfaces). |
| Numbers | Infer literal units from context, preserve exact decimal values until conversion and identify complex component domains under [V1–V4](../language/values.md). |
| Assumptions | Name a `premise` and use `given` for conditional eligibility. There is no unchecked `assume`. See [R3](../language/studies.md#r3-cases-and-filters). |
| Studies | Share background syntax. Combine multiple interventions into one pair. Pin sampling and budgets in the run under [R1–R7](../language/studies.md). |
| Algorithms | Use finite iteration and explicit execution budgets. Approximate postconditions use ordinary numeric comparisons under [F2–F5](../language/functions.md). |
| Effects | Events, triggers, state replacement, checks and transfers are source forms. Library operations declare joint solution and failure rules under [M2–M6](../language/models.md). |
