# Institutional services and lifetimes

[Runnable controls](../../examples/README.md#run-a-bakery-and-a-credit-desk) ·
[Measurements](../benchmarks/lifetimes.md) · [Market rules](markets.md)

## Binding a service

M10.5d extends the shared simulation manifest and Rust IR. A written
mechanism uses existing nominal events, `out command` and `send`. Map
each command port under the binding's `requests` to a pair of route
index and outbound delay in ticks. The route names the qualified event
and contains one `Market.Invoke` action. Its endpoint selects the
operation and service index. The rank pins contention policy. A delay
of zero still delivers in the next logical batch.

```json
{
  "name": "Advance",
  "event": "production.Advance",
  "source": 0,
  "recipient": 3,
  "fields": ["Int", {"Money": 0}],
  "actions": [
    {"effect": {"Market": {"Invoke": {"endpoint": {"Borrow": 0}, "rank": 0}}}}
  ]
}
```

The [source](../../examples/dynamics/production.mr) supplies decisions.
The [job](../../examples/dynamics/production.json) supplies institutions,
provider grants, prices in storage units, calendar and routing. A route
is a trusted deployment binding, including the authenticated source of
any external input. The type checker validates senders and consumers,
field order and units even on dormant routes. The spelling of a function
or an event confers no authority. The compiler lowers a validated
selection to a shared plan with direct book lookup. The accounting
crate stages service changes. Markets stage admission, matching and
notices. The runtime supplies randomness and publishes the whole batch
after ledger reconciliation, postconditions, host veto and archive admission.

Select [named providers](economies/selection.md) for connected owners
and trading populations. Numeric deployment routes remain available.
The generic imports in the early drafts are illustrative. Both supported
paths use the same event grammar and endpoint checks.

## Request contract

The first field is always an `int` generation. It identifies the
representative that issued the instruction, or the intended producer
for a purchase. The table gives subsequent fields in order. Monetary
and instrument kinds carry the currency and asset of the selected
service. Handles and the allowed counterparty come from its checked terms.

| Endpoint and index | Sender → consumer | Further arguments |
| --- | --- | --- |
| Enter, Exit, Replace · mandate | Owner → owner | None |
| Borrow · desk | Borrower → lender | Money amount |
| RepayAvailable · desk | Borrower → lender | Money reserve |
| Refinance · desk | Borrower → lender | Integer serial |
| Default, WriteOff · desk | Lender → lender | Integer serial |
| Recover · desk | Lender → lender | Integer serial, Money amount |
| Hire · workshop | Firm → firm | Shares product |
| Purchase · workshop | Worker → firm | Shares quantity, Price limit |
| ReplacePair · mandate | Owner → venue | Price bid, Price ask, Shares depth |
| Ioc · mandate | Owner → venue | Boolean buy, Shares quantity, Price limit |

The owner can read `Generation` by mandate index. The two parties can
read `Principal` by desk index. The firm can read `Sold` by workshop
index and the venue operator can read `Volume` by book index. These are
typed reads, including the proposed values for postconditions. A
public observer must wait for its own tape delivery.

## Identities and admission

The legal owner, account, grant and custody position persist. The
participant is a delegated role identified by mandate index and
generation. Initially active roles start at one, vacant roles at zero.
Enter requires vacancy. Exit and Replace require activity. Each action
must present the current generation. Exit disables activity. Entry and
replacement check the provider and increment the generation without
wrapping. Exit and replacement cancel both open orders and free only
their unfilled reservations. Stale service commands are refused. No
representative can exercise a new mandate until the next batch.
An owner retains its independent account rights, pending reports and
settlement obligations. A replacement has no right to service an old
loan. This models turnover at a fixed set of principals. Adding a new
legal owner or changing a provider still requires a new plan.

After the ordinary market phases, process membership transitions,
then ranked credit and goods operations, then ranked managed book
commands. Ordinary cash transfers use the remaining availability.
One transition per mandate and at most one accepted servicing operation
per desk are allowed per batch. Equal ranks on the same debit account
or the same sale stock conflict. Independent services may share a rank.
An ambiguous batch, arithmetic failure, expired provider on a new use,
or exhausted storage faults before publication. Economic refusals
commit an unsuccessful receipt. Neither credits nor new product fund
a second use in the same batch.

## Credit and goods

A desk binds a permanent lender account to one borrowing mandate.
The pair is unique per lender account. The same FIFO record represents
the asset and liability. A positive advance must fit available cash
and the aggregate ceiling, including defaulted amounts. Each accepted
advance increments a desk-local serial. The capacity limits simultaneously
open claims. Full capacity is a resource fault. Refusal consumes no ID.

Repay available cash above a nonnegative reserve in FIFO order.
A zero payment is a successful no-op. Stop at a defaulted or foreign
generation. Such a head cannot be repaid by the current representative.
Refinancing replaces the performing head at par, moving its principal to
a fresh serial at the back without a cash posting or temporary extra
capacity. The old serial is in the request and the new one in the receipt.
The lender can default the exact original head, recover a positive
affordable amount up to its balance under the original collection
authority, or write off its remaining defaulted principal. Collection
survives exit. This revolving profile has zero interest. Fixed named
claims retain their existing interest rules.

A workshop binds the issuer's stock and mandate to a worker's account.
One worker has one standing offer per period measured from scenario
start. The example uses UTC days. A hire consumes one offer, pays the
positive agreed wage and issues the requested positive, aligned product
up to the agreed maximum. A sale requires sufficient unreserved stock
and cash at the posted price within the limit. The buyer consumes title
immediately. The receipt records the quantity and paid amount and the
ledger retires those units. Refused operations have no partial effects.
Public benefits and taxes are ordinary bilateral transfers.

## Managed continuous books

Each mandate controls a dedicated bid and ask on one position. Direct
ticket operations cannot bypass the managed book. This profile requires
unit multiplier, no auction, no fees and zero fixed collateral per lot.
Reserve the whole bid at its limit and the whole ask in inventory.
Check both new legs against released own reservations before changing
either. Preserve both old prices, quantities and priorities on refusal.
An IOC requires a free ticket on that side. Cancel any unfilled
remainder. Admission alone never produces a trade.

Within a venue and rank, sort simultaneous requests by route identity,
occurrence and revision, reject duplicates, then shuffle once with the
venue lottery key, realisation, tick, batch and rank. The committed event
order records the permutation. Reuse price-time priority and self-cross
prevention. At a fill count volume once, transfer title and release
price improvement. Zero settlement delay posts cash in that same commit.
Otherwise retain the executed amount as collateral until the existing
clearing mechanism posts cash. Both modes use the same archive protocol.

Only fills produce public reports. Each configured ordered tape route
receives the trade ID, typed price and quantity after its delay. The
first fill of a tick establishes the base for checked address-sized sequence
precedence across logical batches. A public order cannot forge a print.
Private reporting and public delays are independent.

## Inspection and recovery

`Run::market().registers` holds current members, FIFO loans, production
counts and volume. The JSON summary exposes these registers. CSV and
Parquet include `mandates`, `credit_desks`, `open_loans`, `workshops`
and `institutional_events` when applicable. Interpret service IDs using
the endpoint table above. Join decisions to requests by delivery ID and
read accepted amounts in minor units. Count money for borrowing, repayment,
recovery, wages and purchases once. Default, write-off and refinancing
are liability transitions. Taxes and benefits are in `payments`.
Use `trades` and `trade_events` for settlement. Trace-free runs can stream
these decisions without keeping an in-memory history.

Checkpoint validation rechecks FIFO order, generations, aggregate exposure,
book reservations and counts. Keep the same deployment, realisation and
archive at restart. Pre-release plan digests include the new service
fields. Regenerate checkpoints and archives created by older builds.
