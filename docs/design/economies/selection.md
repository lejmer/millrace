# Selecting a written economy

[Multi-sector source](../../../examples/dynamics/sectors.mr) and [job](../../../examples/dynamics/sectors.json) ·
[Market source](../../../examples/markets/session.mr) and [job](../../../examples/markets/session.json) ·
[Measurements](../../benchmarks/sustained.md)

Roles decide when to send, which fields to send and how to react to
available information. An [annual experiment](../../language/deployments.md) binds named custody,
credit, production and exchange services in source. The compiler constructs
the selection described here. External jobs can supply that selection directly. These are pinned built-in providers. The design
drafts' generic module syntax remains separate. Times in jobs are ticks,
currency and prices use minor units and shares use whole units.

## Installation

In `economy.services` define the following maps. Use qualified units,
scenario owners, local link names, and paths such as `firm.cash`.
Resolution produces ordinary scenario IR for the shared checker.

- `assets` binds an instrument to issuer, currency and initial mark.
  `custody` binds a position to its account, asset, opening and optional
  book. A trading mandate has one buy and one sell ticket. Managed
  books support fixed client populations with a singleton operator
  and singleton tape recipients. Tickets and mandates follow sender
  identity. Handlers and clock expressions are shared across members.
- `books` binds operator account, asset, session intervals, tie lottery,
  gross settlement delay and ordered tape handler paths with delays.
  The named profile uses unit tick and lot, zero fees and full reservation.
- `desks` binds lender and borrower accounts, ceiling and FIFO capacity.
  `shops` binds inventory, worker, wage, maximum product, price and
  shift period. Use singleton actors for these services. A scenario can
  also have populations, including trading clients. A lender, borrower,
  producer or standing worker must remain a singleton even for an unused
  service or a population of size one. See [Sundvik](../../../examples/sundvik/README.md).
- `commands` attaches a checked service action to a link from an
  `out command` port. Select `Ioc` or `ReplacePair` by mandate account,
  `Hire` or `Purchase` by shop, or a [credit operation](../institutions.md)
  by desk. The receiving handler still runs. Service eligibility,
  holds, quantity, money, title and timing are checked at commit.
  A valid command may be refused. When services are installed, every
  live command link requires an entry. Use `{"operation":"Handler"}`
  with rank zero for a command intentionally handled entirely in source.
  A missing consumer reports MR-B017 at the source link. Without a
  services section, source handlers work directly.

## Arms and measurements

Use `economy.parameters` for constant role parameters, for example
`{"clients.trade.participation":{"Real":0.5}}`. Preserve the value kind.
A direct or transitive dependency on a creation sample rules out a
constant override even when all draws coincide or the roster has one member.
MR-B016 identifies the argument and its corresponding parameter.
Use `economy.substitutions` for a compatible alternative visible in the
original mechanism's module, for example
`{"family.consumer":"FixedBasket"}`. Keep the same interface (including scalar output types), bindings
and grants. Each arm starts from its own initial state. Never apply
another arm's checkpoint or infer response agreement from compatibility.

Select one of `economy.metrics`, a written periodic experiment or a raw
series plan. Metrics specifies an arm, a common period and a map of
request names to sources. The resulting [series](../series.md) is
owner-only. Account, position and tape reads select singleton slots.
Route flows aggregate all sender lanes of one template.

| Source | Argument | Semantics |
| --- | --- | --- |
| Balance, Position, Principal | Account, custody name, desk | Closing posted cash, title or outstanding principal |
| Paid | Account | Accepted outgoing ordinary transfers in the period |
| Traffic | Link or handler path | Delivered envelopes, including opportunities without a resulting command |
| Accepted, Rejected | Command link | Service decisions, independent of subsequent fills |
| Amount, Quantity | Compatible command link | Sum of accepted receipt amounts or quantities in their checked unit |
| Traded | Book | Shares matched during the period, once per fill |
| LastPrice | Tape handler | Last price delivered in this period, missing without a print |

The final partial period remains open in the checkpoint. Detailed
payment, service, trade and settlement rows can be exported alongside
the series. A tape print occurs at its own availability time.
