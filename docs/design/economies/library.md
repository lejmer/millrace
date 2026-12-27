# Proposed contracts used by the examples

[Source rules](semantics.md) · [Lowering](ir.md) · [Current finance module](../../../stdlib/std/finance.mr)

M10.5d ships the [provider-backed command profile](../institutions.md).
Run the [bakery](../../../examples/dynamics/production.mr) and
[quote pair](../../../examples/markets/quotes.mr) with their matching
manifests. The generic import surface below remains a design target.

These are proposed standard-library interfaces and reproducible example
profiles. They are part of the design, not available imports in today's
compiler. Generic service implementations can be provider-backed.
Register nominal payload schemas, typed arguments, result types, protected
reads, possible economic effects, authorisation, numerical failure rules
and version in the same catalogue used by the Rust frontend. Do not
recognize a function by spelling in the parser or grant rights through
a user-defined function with the same name.

## Common contract

C is a currency and A an instrument. Write M for `Money<C>`, Q for
`Shares<A>`, P for `Price<C, A>` and H for `Account<C>`. These are
abbreviations in this document. The examples use SEK with two decimals,
one instrument unit per share and exact rational money. Source `3` in
a money position is 300 öre. Storage-unit fields in an external job
are already scaled. The expected resource type fixes generic arguments
on resource descriptors. Service template arguments are explicitly
specialized. Other calls infer types from inputs as in F1.

- `std.finance` supplies `account(opening = M)` as an issuance request
  for H. The provider verifies nonnegative opening cash, owner, currency,
  effective interval and the initial ledger. `posted(pos H) -> M` and
  `available(pos H) -> M` are authorised entry-snapshot reads. The
  latter removes locked funds. Neither includes pending credits.
- `std.stochastic` supplies `per_second(pos real) -> Rate`, an inverse
  time quantity, and `Intensity(rate = Rate)`, a point clock yielding a
  nominal arrival with its occurrence identity. Both require a finite
  nonnegative rate. A clock with constant zero rate never fires.
- `Bernoulli(probability = real)` returns a Boolean. `Pick(low = T,
  high = T, probability = real)` chooses high on success and low
  otherwise. Require p in [0,1]. For this profile use the same discrete
  open uniform support as M5 and test U < p, making 0 and 1 deterministic.
  `UniformInt(low = int, high = int)` is inclusive with rejection of
  excess bit patterns, including at the endpoints. Reject reversed
  limits. Named samples can return joint nominal marks in other profiles.
- `CompoundPoisson(rate = Rate, high_probability = real)` emits marked
  jumps with unit-exponential spacings in integrated time and independent
  unit signs. The mark exposes `high: bool` for the positive jump, drawn
  with the Bernoulli convention above. The cumulative process sums the
  signs. This profile uses only its jump events. Use distinct component
  addresses for times and marks. Pin the versioned exponential transform,
  rounding, quantisation and solver settings with the realisation.
- For all three examples start at UTC midnight, use every civil date,
  no offset change, admitted receipts only from configured links and
  grants covering the selected run. The deterministic control uses
  one tick per second. The stochastic profiles use 1,000,000 ticks per
  second, upward crossing quantisation and a maximum time error of one
  tick. Use the same law versions, seed, replicates and numerical policy
  in paired arms. Pin all external inputs and the horizon in the job.
  The proposed reference cases use seed 17, replicate 0, group 0, one
  paired case with weight 1. This is a replay case. Distributional tests
  require multiple independent replicates and declared precision.

## Circulation

[Program](circulation.mr) · [Existing executable](../../../examples/dynamics/circulation.mr)

Use the [original job](../../../examples/dynamics/circulation.json) as
the external control. The one external Turn has the household as its
authorised sender. Admit no other external payments. All transfers obey
M4. Resolve the start to the firm's own wallet as payer. The named links
use ordinary payload constructors and reverse the roles on each hand-off.
Run through 315,359,999 inclusive for 3,650 complete days. Compare every
payment with the [independent oracle](../../benchmarks/circulation.md).
Changing only the family reduced amount to 4 with regular amount 4
also exercises the original first-day refusal. The [daily job](../../../examples/dynamics/turns-series.json) selects
the stocks, household spending, refusals and a balance distribution.

## Production and credit

[Program](production.mr). The example uses explicit, deliberately small
institutions. The program imports proposed goods and credit services.
The services own mechanical validation and
atomic postings. Timing, production policy, credit demand, tax and
household behaviour remain in the written model.

| Proposed interface | Contract |
| --- | --- |
| `std.goods.Inventory<A>`, `inventory_in(opening = Q)`, `inventory(pos Inventory<A>) -> Q` | Owner-scoped stock, nonnegative opening units, authorised title read. |
| `Shift<C,A>`, `hire(pos H, wage = M, product = Q)` | One offered shift, wage recipient and output. Require positive wage and output, a standing labour offer by that worker, and the firm's production grant. |
| `Workshop<C,A>(wallet = H, stock = Inventory<A>)` | Receive shifts at `shifts`. Commit one wage, consume one offered unit of labour and issue the declared product together. A refusal yields none of these. |
| `Purchase<C,A>`, `purchase(pos H, quantity = Q, limit = P)` | One use of a buyer's authority, bounded by the positive quantity and limit. Validate again at delivery. |
| `Counter<C,A>(wallet = H, stock = Inventory<A>, price = P)` | Receive purchases at `orders`. Require price ≤ limit, sufficient available cash and stock. Transfer cash and title and immediately consume the purchased units in one transaction. Refuse in full otherwise. Publish cumulative accepted quantity as `sold: Q`. |
| `std.credit.CreditRequest<C>`, `borrow(pos H, amount = M)`, `repay_available(pos H, reserve = M)` | Request a positive advance or authorise a payment from available cash above a nonnegative reserve at execution. |
| `CreditDesk<C>(wallet = H, ceiling = M)` | Receive `requests`. Admit a new loan if the lender has cash and total exposure to the borrower after advance is at most the ceiling. Distinct claim per advance, zero interest here. Apply repayment up to outstanding principal in origination order. Zero payable is a no-op. Publish total principal as `outstanding: M`. |

A service receives requests through an authenticated endpoint. A
descriptor is inert until the resource or send boundary. The runtime
checks the service, delegated right, amount, counterparty and permitted
use, then consumes a request at most once. A general account handle is
insufficient. The household offers one shift per active date under the
pinned labour agreement, even on a day without a hire. Unused offers
expire. Record consumption and issuance separately from transfers.

**One-day oracle.** Use a no-jump realisation. At 07:05 the bank advances
3 in the baseline. At 08:00 the next batch pays 3 and creates four units.
The treasury transfers 1 at 09:00. At 12:00:10 the household spends 4.
The firm pays tax of 1, then repays 2 at 17:05, retaining 1. Closing cash
in firm, family, government, bank order is [1, 0, 1, 29] SEK. Debt is 1,
sales are four, inventory is zero. With ceiling 2 the advance is refused,
no shift is funded, the attempted sale lacks stock, and cash closes at
[0, 1, 0, 30]. Debt and sales are zero. Both arms conserve 31 SEK.
In a second control issue a stress bulletin at 07:50. The 08:00 decision
uses it immediately, but the household cannot see it before 08:20.

## Exchange

[Program](market.mr). The exchange is open continuously in this profile.
Investor activity follows the declared civil-time curve. The manager
can trade at a fixed time. The dealer refreshes on its own elapsed clock.
The example deliberately permits clients with no affordable order.

| Proposed `std.exchange` interface | Contract |
| --- | --- |
| `Position<C,A>`, `position_in(pos H, opening = Q)` | Issue a position and register its trading mandate with the linked account. Reconcile nonnegative initial supply. Each position in this case has its own account. |
| `inventory(pos Position<C,A>) -> Q` | Authorised title for that position. Use a single exported inventory operation for holdings in each example module. |
| `Trade<C,A>`, `last_price(pos observation, fallback = P) -> P` | Read the last visible transaction price. Use the positive fallback only before the first visible trade. This read handles absence explicitly. It never suppresses permission, validity or revision errors. |
| `equity(pos Position<C,A>, pos P) -> M` | Posted cash plus title times mark plus unsettled cash receivable less payable. Holds limit capacity without reducing equity twice. No external debt or other instruments in this profile. |
| `bounded_shift(pos P, ticks = int) -> P` | Add signed venue ticks with checked arithmetic, explicitly clamping the result to one tick at the lower end. Use the unique linked venue's tick rule. |
| `capacity_at(pos Position<C,A>, buy = bool, limit = P) -> Q` | For buys, floor available cash divided by limit to whole lots. For sells, use unreserved holdings in whole lots. This snapshot estimate gives no reservation. |
| `Order<C,A>`, `ioc(pos Position<C,A>, buy = bool, quantity = Q, limit = P)` | Immediate-or-cancel request. Require positive lot-aligned quantity and tick-aligned limit. Match eligible resting liquidity, cancel any residual. |
| `replace_pair(pos Position<C,A>, bid = P, ask = P, depth = Q)` | Atomically replace the owner's two quotes or preserve the old pair on refusal. Validate bid < ask and reserve both legs using released own reservations. Never self-cross. |
| `OrderBook<C,A>(tick = P, lot = Q)` | Receive `orders`, publish `tape` for executed trades only and cumulative traded shares `volume: Q` counted once per fill. |

The initial mark of 100 is a valuation assumption. No trade prints until
a match. Owners have immediate private access to their own committed
ledger and holds. Public transaction reports have the link delays shown.
Multiple prints share the venue's explicit sequence precedence. A
non-owner cannot inspect the book or another client's equity by path.

Use unit multiplier, no fees or credit, full reservation at limit, no
shorts, price-time priority and the older resting price. For this
profile cash and title settle at fill. Unfilled orders do not count as
transactions. For equal arrival times use an explicitly pinned venue
lottery over stable request identities, with a collision-free permutation
drawn once per tie. Publish the outcome and replay it. Never use thread
order. Requests from roles sharing a position compete under that policy.
Reject insufficient resources without creating negative balances. Model
latency on outbound orders separately from report delivery. Later
settlement, auctions and different venue rules require their own checked
profiles. The new request kinds require real library and engine support.

**Conditional sizing control.** Take a client with 5,000 SEK, 50 shares
marked at 100, risk 0.03 and baseline activity 0.01. At 09:30 the
opportunity rate is 0.01 × 1.8 × 0.5 × 0.03 = 0.00027 per second.
Hold the mark fixed. A buy with four parts has a budget of 300 SEK.
At 100.02 the desired quantity is two whole shares. With one part it
is zero, so the handler emits no message. With the same risk and 25,000
SEK initial cash, the high-capacity rate is 0.00054 and the four-part
budget buys eight shares. Check these values before applying fills or
competing holds. Compare rates within the declared binary64 tolerance
and quantities exactly.

**Small control.** With one maker at target, no other resting orders and
a reference mark of 100, the first pair is 99.98 and 100.02 for 100 shares
each. A buy for three at limit 100.02 produces one fill for 300.06 SEK,
three shares of volume and a three-share inventory reduction. Check the
public print after 50, 200, 500 and 1,000 microseconds for the respective
observers. With an unaffordable order or a limit below the ask, no
transaction prints. An actor using only a delayed public mark cannot
react to that print before delivery.
