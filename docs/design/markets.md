# Markets, custody and settlement

See [institutional services](institutions.md) for revolving credit and
the fully reserved book profile. The fixed collateral rules below
apply to ordinary ticket instructions.

## Follow the original fund

From the repository root, build the CLI and run the [original model](../language/examples/rebalancing.mr)
with the [market manifest](../../examples/markets/fund.json).

```sh
cargo build --locked --release -p millrace-cli
target/release/millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12
```

The manifest binds a model instance to a route. The model still owns
the decision. Its outputs list puts `buy_shares` in result slot 0.
The `Place` action consumes that result and the visible quote on route 2.
The quote supplies a limit. Only the book supplies the execution price.

| Tick | Observable effect |
| --- | --- |
| 1 | The seller offers five shares at 2,400 öre. The fund receives both returns, a reference price of 2,500 and the opening signal. |
| 2 | The gain on A is 10,000,000 × 0.40 × 0.005 = 20,000 öre. B's target increases by 6,000. Two whole shares fit. |
| 2, batch 0 | The older ask sets the price. Title moves immediately. The fund owns 1,202 shares, the seller owns three. The seller has a 4,800 receivable. Cash has yet to move. The buyer has 200 locked and owes another 10 in fees on top of the trade price. |
| 2, batch 1 | Each side receives a fill. The seller still has zero posted cash. |
| 4 | The supplier payment of 4,000 fails. Only a successful receipt generates confirmation for the bank. |
| 5–6 | Missing confirmation at the deadline triggers one loan of 4,000. Receipt of the advance permits a retry. The supplier gets paid. |
| 7 | The buyer pays 4,810, the seller receives 4,800 and the venue earns 10. The buyer's hold is released. |
| 8 | Settlement reports arrive. |
| 10 | The seller repays the loan and retains 800. The bank's balance returns to 10,000. |

The [simulation report](cli.md#simulation-reports) shows the trade,
account balances and loan status. Pass `-v` to see queue links. For a
privileged machine view, use `--format json`. Read `items` in order.
Each market item pairs its record with the market event from that
delivery and action site. A fill, deferral or settlement references the
same entry in `summary.market.trades`. Compare its `filled`, `due` and
`settled` times. The final cash vector in `summary.balances` is
`[2995190, 800, 10, 10000, 4000]`. The loan's `posted` flag remains
true after repayment. Look at `summary.resources.debts` for current exposure.

Change only `scenario.market.venues[0].settlement_delay` to 0.
The cash posts at (2, 1). The first supplier payment succeeds and the
loan remains undrawn. Both runs close with identical cash. Changing
the first return from 1/200 to 1/400 also changes demand to one share.

Save to a new file, then restart in another process with the same inputs.

```sh
target/release/millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12 --pause-after 5 0 --save loan.mrc
target/release/millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12 --resume loan.mrc
```

The current checkpoint tag is `MRDYN005`. Regenerate earlier checkpoints.
The digest covers source bindings, all grants, rules, solver settings,
initial balances and deliveries. Restore checks the ledger, heap,
pending prefixes, hold totals and latest solutions. The checksum detects
corruption. As with M5, use trusted snapshots from a compatible build.

## Authoring and authority

The [simulation boundary](dynamics.md) separates typed calculations in
`.mr` from the institutional configuration in a serialized job. Use
[MarketIr](../../crates/millrace-model-ir/src/market.rs) under
`scenario.market` in JSON or the equivalent Rust builders in
[`millrace::market`](../../crates/millrace/src/market.rs).
The declarative operations are [MarketOpIr](../../crates/millrace-expression-ir/src/market.rs)
inside `EffectIr::Market`. They take typed reads, including model results.
These are library mechanisms. They add no parser keywords.
The Rust API can serialize the same IR with Serde.

All references are zero-based in the pinned plan. At the source boundary
`units` holds fully qualified unit identities. `Money` stores minor units,
`Shares` integral quantities, `Price` positive minor units per instrument,
`LotSize` positive shares per lot and `Ratio` an exact signed numerator and
positive denominator. Products and payments use checked arithmetic.
A position links one instrument to its owner's settlement account.
Inventory increments, marks, multipliers and currency belong to the
instrument. Marks value inventory without creating cash or executions.

Use `Provider::issue(scope, &accounts)` or supply the equivalent grants.
The supported provider is `std.finance.Account` version 1. Each local
account slot resolves to a distinct serial in that scope. Its grant must
match owner and currency. Validity is [from, until) in ticks. Account
slots are opaque in source. Trusted run authors configure issuance.
Copying a slot does not transfer rights. Ingress and protected accesses
check liveness, including historical reads. An ordinary payment requires
the debit owner or a delegate. Market instructions use the registered
owner, issuer, creditor, debtor or venue operator. All action signatures
are checked even if the guard is false.

[Continuing obligations](hardening.md#m65b-contract-continuity) preserve the
right to settle a prior fill or discharge an existing debt after grant
expiry. They confer no authority to open a new position. See also
[joint equation units](hardening.md#m65e-joint-equation-units).

## Custody and contracts

- `Supply` issues from the registered issuer or retires the holder's free
  units. `Move` changes title within an instrument. `Mark` updates the
  issuer's valuation. Read total title with `Inventory` and cash net of
  collateral with `Available`. Rust also provides `Resources::valuation`.
- `Advance` transfers principal once. Both balance sheets reference the
  same debt. `Outstanding` reads its current carrying amount. Active debt
  accepts lender interest in basis points, borrower repayment or lender
  default classification. Defaulted debt accepts recovery from the
  borrower or creditor write-off. A zero residual closes the debt.
  Default alone posts no cash. Repayments above the residual or
  available funds are refused. An illegal transition fails the batch.
- `Convert` debits base from the customer, credits base to the dealer and
  transfers terms in the opposite direction. Multiply base minor units by
  numerator/denominator to obtain terms minor units. Check the directed
  pair, validity [from, until), increment and funds on both sides.
  Inexact interest and conversion fail. No implicit rounding occurs.

The shared transaction reconciles changed cash by currency, stock against
supply by instrument, valid holds, claim identity and available balances.
An opening snapshot cannot spend new credits or resell acquired inventory
in the same batch. The explicit clearing set below permits internal offsets.
Invalid proposals and runtime vetoes publish no title, loan, order, notice
or partial solver result.

## Continuous venues

An instruction names a ticket with a fixed venue, side and position.
Sessions are ordered, disjoint half-open tick intervals. Open orders persist
across sessions. Admission requires a positive aligned limit and quantity.
Asks reserve available inventory. Bids reserve collateral per lot.
Closed sessions, insufficient resources, invalid increments and stale
order status produce refusal records. A refused amendment preserves the
resting order. Withdrawal may release a reservation outside a session.

Within a batch the mechanism processes due clearing, debt service,
conversion, supply changes, moves and marks, then early withdrawals,
ranked instructions, auctions and late withdrawals. Then process mandate
changes, ranked goods and credit services and managed orders. Ordinary transfer
requests then compete for remaining cash under the M5 priority rule.
Use separate logical batches for competing financial debits, two updates
to one ticket or competing placements on different venues sharing a
reservation source. Ambiguity is a conflict. The lowest distinct
instruction rank acts first within the venue. Ticket IDs never break
price-time ties. A reduction at unchanged price keeps priority. An
increase or price change goes to the back at that price.

Continuous crossing takes the best bid and ask at the older order's
price until the spread opens. A self-cross cancels the newer remainder.
A simultaneous withdrawal runs first under `CancelFirst`, last under
`ExecuteFirst`, or faults on an actual execution or update tie under
`RejectTie`. The session, lot, tick, charge and collateral rules are
venue data. A venue instrument cannot also declare a separate transaction
price feed. An independent reference quote used by a strategy is legal.

## Joint clearing

```sh
cargo run --locked --release -p millrace --example markets
```

The [auction](../../crates/millrace/examples/markets/scenario.rs) declares
two integral rows, 2p + q = 200 and −2p + q = −188, with q ≥ 0.
Adding them yields 2q = 12. The unique solution is (97, 6).
At equal asks, the earlier rank gets four units and the second gets two.
The buyer pays 582 plus six in fees. Closing cash is
`[9412, 194, 388, 6, 10000]`.

The solver admits 1–64 named unknowns with finite inclusive aligned
integer grids. Each row has an integral right side and a nonempty list
of distinct variable indices and nonzero coefficients. Each row declares its right-hand unit. Coefficients default to
dimensionless integers. For a dimensional coefficient supply its variable,
numerator and denominator in `coefficient_units`. The checker verifies
every product against the row, including currency and asset identities.
Both price coefficients in the example carry shares per unit price.
See [dimensional validation](hardening.md#m65e-joint-equation-units). Variables carry kinds and auction outputs must match
the instrument's price and share kinds. Relations are `Equal`, `AtLeast`
and `AtMost`. Search prunes prefixes with checked i128 interval bounds.
Convergence means exact satisfaction of every row on the declared grid.
The budget counts the root and every attempted prefix, including pruned
ones. Overflow, exhaustion, infeasibility and non-uniqueness have distinct
diagnostics.

`Unique` requires a completed uniqueness check. Lexicographic minimum
and maximum follow declared variable order. `Any` uses ascending
lexicographic order and alone may specify a complete feasible fallback
after budget exhaustion. A fallback is checked at compile time and use.
`Solve` publishes all variables together. The owner can read a
`Solution` in a later batch. In reports the solution event gives a
half-open range in `market.solutions`.

An auction venue defers crossing until its operator solves the designated
problem. The first two variables give the uniform price and exact volume.
The venue verifies the session, grid, both limits, different owners and
sufficient matched volume. Failure rolls back the proposed allocation
and solution. A failed allocation never silently selects another root.

## Settlement and disclosure

Each fill creates one obligation. The buyer owes quantity × price ×
multiplier plus a fee per lot. Title passes on execution. Collateral
stays locked through settlement. The venue schedules its own empty
`Clear` route at the due tick, or in the next batch for zero delay.
A clearing set contains the committed unsettled prefix due at that venue.
Gross funding requires all debits. Multilateral funding offsets only
the credits of that set in the same currency. Both count the relevant
collateral toward capacity. Every underfunded account has its own gap.
A failed set leaves every trade pending and every hold intact. Model
the funding response and deliver another `Clear` to retry. Paid claims
cannot post twice.

Fill and settlement routes are optional, separate and reserved for the
venue. Each sends trade index, success Boolean and signed cash amount
including the buyer fee. On failure the amount describes the obligation.
Fill messages arrive next batch. Reports follow the settlement attempt
by `disclosure_delay`. Only the designated recipient can read the message.
`Run::market` and the CLI report expose the researcher's privileged view.
