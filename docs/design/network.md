# Composing and replacing economic mechanisms

Follow the [CLI setup](../../examples/README.md#run-the-examples) and run from the repository root.

```sh
cargo run --locked --release -p millrace --example economy
millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/network.json --through 57720
```

The [economy](../../crates/millrace/examples/economy/scenario.rs) uses
the [Rust API](../../crates/millrace/src/network.rs). The smaller
[manifest](../../examples/dynamics/network.json) binds the written
[Shock model](../../examples/dynamics/funding.mr) to a research role.
The VM evaluates `centred` at tick 57300. Its first result travels over
link 30 to the fund at 57301. The CLI test pauses with this value in
flight. A changed delay invalidates the checkpoint.

The run manifest supplies instances and wiring. Both frontends feed
`ScenarioIr.network` to `compile_scenario`. Existing jobs can omit it.
There is no second expression language for the graph. Use a written
model for a general computation and bind a typed result at its route.

## A hand control

Tick 0 records an external lending envelope of 400 or 0. Only the former
meets the bank's threshold for a 400 loan to the fund. Both runs open
with 210 at the fund, 60 at the firm and 1,000 at the bank. Money is in
integer minor units. One lot contains one good.

| Tick | Mechanism | With credit | Without credit |
| --- | --- | ---: | ---: |
| 1 | Bank advances the loan. The household supplies two hours and the foreign sector ships two goods. | 400 | 0 |
| 2–3 | The firm uses both hours at three goods per hour and pays wages of 60. | 6 produced | 6 produced |
| 4–5 | Export one good. Offer the remaining inventory at 100. | 7 offered | 7 offered |
| 6 | Fund cash available for a bid | 610 | 210 |
| 7 | Bid crosses the resting offer. Title changes hands. | 6 | 2 |
| 9 | Cash to seller plus fee to venue | 600 + 6 | 200 + 2 |
| 10–11 | In-kind distribution to the household followed by consumption | 6 | 2 |
| 11 | Domestic goods left | 1 | 5 |

The six demand members each request one unit if cash reaches their own
threshold `101 × i`, for `i` from 1 to 6. Thus demand is the sum of
six indicators. The simulation derives the quantity from available
cash. The table is an independent check. The good moves across the
external boundary in kind. There is no implicit cash leg on either move.

| Account | With credit | Without credit |
| --- | ---: | ---: |
| Fund | 4 | 8 |
| Firm | 600 | 200 |
| Household | 60 | 60 |
| Venue | 6 | 2 |
| Bank | 600 | 1,000 |
| Foreign | 0 | 0 |
| Total | 1,270 | 1,270 |

The outstanding bank claim is 400 or 0. Counting that claim as additional
cash would double count financing. `Run::stock_flow` checks a nonempty,
duplicate-free set of positions for one instrument against accepted
market records. Opening plus issuance and imports must equal retirement
plus exports and closing. A domestic fill cancels inside the group. For
the fund alone, the purchase crosses the boundary at tick 7 even with
settlement pending. This query requires retained evidence.

`first_difference` compares privileged committed traces under a shared
slot layout. The first difference here is record 1 at tick 0, the
envelope itself. The test also varies fees behind an identical fill
index. Market comparisons follow the recorded trade or solution range
and exclude later settlement from earlier fills. Keep stable slots in
both plans. The function checks actor and route identities. It cannot
establish equality of unrecorded state or prove causal necessity.
Record the intervention explicitly and hold the other inputs fixed.

## Wiring contract

- `NetworkIr` contains subsystem, definition, role, binding, response
  and link tables. References in the manifest are zero-based slots.
  Keys are stable within each kind. Place the unique root first and
  each parent before its children. Lowering assigns subtree intervals
  without recursion. `Run::boundary(scope_slot)` returns the active cut
  with original link and leaf keys and direction. Resolve each key with
  `NetworkPlan::link` to expand. No ledger moves during inspection.
- One role instantiates one reusable definition for one actor. Give
  the actor more roles for more independent interfaces. Ownership stays
  with the actor. A role has an input, an output or both. Its binding
  entry is null exactly when it has no output. An output reads one
  permitted argument from a trigger delivered to that actor.
- `Endogenous` uses an authorised read. `External { source }` and
  `Replay { series, vintage }` label a field or literal at an external
  trigger. Keep series values and occurrence identities in the input
  events. A label records provenance and does not verify the dataset.
- An input uses a dedicated unordered route with one field. Its
  recipient owns the role. Its declared source must be the producing
  actor, including for dormant links. Use separate ports for distinct
  source authorities. Match kind, currency or asset, and channel exactly.
  Account handles cannot cross these links. Explicit lot and production
  factors are positive integers. A production response computes a
  requested quantity. Only an authorised ledger action creates supply.
- `Signal` requires an explicit route validity window. `Event` carries
  an occurrence. Neither can directly post a transfer or market action.
  `Request` can trigger those checked effects and allows at most one
  connected destination per output. A report fan-out cannot replay
  the source payment. The existing grant and budget checks still apply.
- `One` requires one active incoming link and `Optional` allows zero
  or one. `Collect` delivers each link separately, including parallel
  links. `Sum` admits integer, money or share observations with equal
  delays. Each link contributes once per active publication. No
  publication means no delivery. The runtime sums in signed 128-bit
  storage and checks the final 64-bit result before commit.
- Responses include pass-through, constants, thresholds, lot conversion,
  production, populations and lotteries. A population uses keyed bands
  sorted by threshold with inclusive prefix sums. A lottery requires
  a declared uniform driver on (0, 1) and takes the success branch for
  a draw below its probability. Activations sharing the same driver
  and occurrence share the sample. Give independent sources different
  driver addresses.

## Time, edits and recovery

At each batch, evaluate each connected publisher once per trigger on the
frozen entry snapshot. Stage proposed deliveries with other effects. Zero
delay advances one batch, positive delay advances the tick. Feedback uses
the existing batch limit. Sort by semantic keys before assigning delivery
IDs. Single contributions use the source occurrence, revision, role,
route, link and target. A sum has one occurrence per receiving role and
source instant, independent of the contributor set. Full tracing retains
`Published` and `Routed` evidence. Compact reduction keeps one result
per touched sink. Veto or overflow discards the entire trial.

`Run::edit(expected_sequence, changes)` atomically applies `Enter`,
`Retire`, `Connect` and `Disconnect` by stable key. The reserve of
possible roles and links is compiled up front. A key progresses from
ready to live to retired at most once. Close incident links in the same
transaction as retirement. Check final multiplicity before changing any
index. `role_status` exposes activity and the last affected revision.
`changes` records effective tick and sequence. A link is active from its
opening sequence inclusive until its closing sequence exclusive.
`link_active` also answers historical queries. Same-tick edits are
ordered by committed sequence.

Retirement stops future publications. Already bound deliveries, orders,
loans, scheduled actions and settlement authority stay with their original
parties. A new role acquires no predecessor rights. `replace_population`
requires all the incoming links of a sum inside the selected subsystem.
Replace private, single-destination, inbox-free producers with the same
binding. The port, timing, actor, origin, argument and driver stay pinned.
Use distinct dormant keys for the new participants.

`Run::substitute` switches checked plans at a committed sequence. The
interface digest pins the entire scenario layout, binding capabilities,
response slots, solver controls, information, kernel revision, drivers,
market, grants, clocks and retention. Only typed response bodies may
differ. A new member table can have a different size. All mutable slots
retain their identity. The runtime records both digests and keeps existing
queues, histories and obligations exactly once. Arbitrary state remapping
and changing an account owner are outside this contract.

`MRDYN005` stores the revision and migration journals, excluding transient
indexes. Restore with the exact current plan and realisation. Rebuild
the indexes and validate journal ordering and transitions. Use
`Run::restore_migrated(old, new, bytes)` for an explicit switch, or
`restore_with_laws` followed by `substitute` for custom laws. Retain all
prior plans for historical interpretation. Regenerate older checkpoints.
The checksum detects corruption in trusted artifacts. It does not
authenticate an untrusted author.

## Testing a resolution claim

`Pair::compatible` checks the external contract. `Study::evaluate` takes
a baseline pair, an intervention pair, a common horizon and replicate
root, a map for each resolution, tolerance and alpha. Keep slot meanings
stable across both arms. Sum distinct listed cash, debt, stock or settled
volume measures in a single declared kind. A map defines the observable.
The caller is responsible for economic comparability and avoiding overlap
between conceptually related measures.

Run all four cases with common replicate addresses. Compare empirical
CDFs of the baseline, intervention and within-replicate difference
(intervention minus baseline). For each pair report the supremum distance
and clip its confidence interval to [0, 1]. Under independent identically
distributed replicates, the two-sided Dvoretzky–Kiefer–Wolfowitz bound
and a union bound over six CDFs give simultaneous radius
`2 sqrt(log(12 / alpha) / (2 n))` for the three distances. Dependence
within a replicate is allowed. Only accept if all three upper endpoints
are at most the tolerance. A failed upper-bound test alone can mean
insufficient precision. A lower endpoint above tolerance shows a miss.

For settled volume at tick 11, 512 replicates, alpha 0.05 and tolerance
0.16 the radius is 0.14632.

| Candidate | Compatible | Baseline | Intervention | Paired effect | Within tolerance |
| --- | --- | ---: | ---: | ---: | --- |
| Two goods below 606, six otherwise | Yes | 0 | 0 | 0 | Yes |
| One or two with equal probability | Yes | 1 | 0.505859375 | 1 | No |

The first rule only matches the tested cash levels. At 505 the detailed
rule requests five and the replacement requests two. The lottery
uses the same addressed sample in both arms, so its effect is always
zero while the reference effect is −4. Neither test establishes a
general equivalence or an empirical claim about real households.
