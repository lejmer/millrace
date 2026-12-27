# M10.5 design · Writing an economy

**Design accepted for M10.5.** The examples use `pop` for populations
and `res` for owned resources. They are grammar-checked design examples.
M10.5a1 implements the [singleton subset](../../language/models.md#m7-singleton-actors)
in the [runnable payroll example](../../language/examples/owners.mr).
M10.5a2 implements [handlers, links and starts](../../language/models.md#m8-handlers-and-links).
Run [turns](../../language/examples/turns.mr) and [compare the two paths](../../benchmarks/turns.md).
M10.5a3 implements [population creation and dispatch](../../language/models.md#m9-fixed-populations).
Run [the shift example](../../language/examples/population.mr) or [repeat the scalar comparison](../../benchmarks/population.md).
M10.5b implements [occurrence clocks and marks](../../language/models.md#m10-occurrence-clocks).
Run [arrivals](../../../examples/README.md#simulate-order-arrivals) or [compare the two schedules](../../benchmarks/clocks.md).
M10.5d implements [institutional services](../institutions.md) with
[runnable written controls](../../../examples/README.md#run-a-bakery-and-a-credit-desk).
M10.5e implements [periodic recording](../series.md) and
[streaming exports](../../../examples/README.md#export-daily-series).
M10.5f ships [two integrated workloads](selection.md) through named providers.
The generic imports in the drafts remain illustrative. The [original cash control](../../../examples/dynamics/circulation.mr)
remains runnable.

[Language rules](semantics.md) · [EBNF changes](syntax.ebnf) ·
[Semantic and execution IR](ir.md) · [Library contracts and hand calculations](library.md) ·
[Gap analysis](../../reviews/sustained.md)

## Read the programs first

| Complete draft | Question | Design pressure |
| --- | --- | --- |
| [Circulation](circulation.mr) | How can the household changing its spending eventually lower the firm's wage? | One initial event, named connections, a delayed feedback loop and exact agreement with a known control. |
| [Production](production.mr) | What happens when the lender's ceiling falls below payroll? | Credit, labour, goods, taxes, transfers, common jump shocks and unequal information delays. |
| [Stock market](market.mr) | What changes when client activity doubles? | 100,000 heterogeneous clients, shared capital, intraday intensity, random order marks, inventory-sensitive quotes and different latencies. |

A researcher authors policy, connections and measured quantities in
source. A pinned run supplies data, rights, calendars, numerical settings,
horizon and realisations. The compiler resolves names to stable identities
and the runtime schedules the interactions. No user-authored integer
wiring is needed. A configured grant still requires explicit authority.

## Design choices

1. **Actors and roles.** The actor owns resources. A role is a named
   installation of a mechanism. One institution can run a scheduled
   portfolio rule and a tactical strategy against the same position.
   Buy-side and sell-side are descriptions of behaviour. Neither needs
   a compiler-defined actor class.
2. **Populations.** A population contains independently addressable
   owners with shared code. A creation sample fixes one client's risk
   appetite in the market example. The same concept can evolve through
   explicit state, observations or processes in another model.
3. **State and resources.** Private state changes through `next`.
   Money, title, debt and reservations have resource identities and
   checked transactions. A state update cannot manufacture a settled
   balance. Handles remain opaque.
4. **Information.** A named link carries typed messages. An `on` endpoint
   reacts to each delivery. An `obs` endpoint supplies a visible value
   when a decision demands it. Time of occurrence and time of availability
   are distinct.
5. **Activation.** Keep civil `at` schedules, add elapsed `every`
   schedules, and allow handlers for inboxes and process occurrences.
   Use `func` for ordered algorithms. Handler bodies describe proposed
   effects on one snapshot.
6. **Randomness.** A process persists through time. A sample is a
   named value at creation or activation. A market opportunity can
   produce no order, one conditional order or multiple explicitly
   modelled messages. Changing the rate preserves accumulated hazard.
7. **Institutions.** Order entry, market making, production and borrowing
   use typed library messages and services. A command has a specific
   authorised consumer. A public observation may have many recipients.
   Preserve the existing direct transfer operation.
8. **Composition.** Reuse `scenario` for the network, `expt` for the
   question, `intervene` for alternatives and `record` for observations.
   Keep the same typed boundary for generated programs, Rust, the visual
   frontend and replacement of a subsystem. A compatible replacement
   still needs independent evidence for equivalence of results.

## Implementation sequence

Each slice includes the relevant specification and grammar changes,
symbol and IR definitions, binding and diagnostics, execution, emission,
round-trip tests and public inspection. Keep unsupported syntax out of
the released grammar until its slice is ready. Carry F3–F5 obligations
and diagnostic locations through every transformation.

| Slice | Implement | Acceptance and counterexample |
| --- | --- | --- |
| M10.5a1 ✓ | Actor, resource and role declarations, named singleton bindings, endpoint identity and nominal payloads. Validate pinned providers. | Project one firm and one household into the existing economic model from text and Rust. Reorder definitions. Deny a same-currency payment from another owner's account. |
| M10.5a2 ✓ | Multiple handlers, guards, named sends, links and initial deliveries. Reuse the current queue and ledger. | Reproduce all 7,300 payments per arm, refusal and restart using named source. Test zero-delay causality, wrong destinations, duplicate proposals and rollback. Validate daily samples against the control. |
| M10.5a2.1–5 ✓ | [Result datasets](../datasets.md) with Parquet and CSV. | [Check](../../reviews/datasets.md) replay, independent readers, memory and throughput before adding populations. |
| M10.5a3 ✓ | Population domains, keyed initialization, coupling, family routing and shared role layouts. | Compare zero, one and 100,000 members against scalar controls. Repacking or adding an unrelated member preserves existing draws. Reject a duplicated command or ambiguous join. |
| M10.5b1 ✓ | Periodic and civil cursors, subsecond delays, process occurrences and scoped mark samples. | First reproduce a fixed list of opportunities. Check a clock fold, a zero rate, an exact grid tie, restored pending work and same-tick bursts. |
| M10.5b2 ✓ | Conditional intensity, discontinuity handling, coefficient dependency analysis, jumps and custom process adapters. | Verify the residual-hazard example, independent and shared shocks, changes in equity and time of day, conditional mark distributions and a delayed report. Compare scalar and grouped scheduling under the pinned replay contract. |
| M10.5b3 ✓ | [Sample ordinary functions](../../language/functions.md#f6-innovation-bindings) with named innovations at creation or per occurrence. | Replay after reordering bindings and restoring a checkpoint. Compare [grouped and scalar paths](../../benchmarks/sampling.md). |
| M10.5c ✓ | [Bounded live state and durable evidence](../trade-archive.md). | Rerun the [settled trade probe](../../benchmarks/circulation.md). Force an interrupted archive write and recover without a lost obligation. |
| M10.5d ✓ | [Typed institutional services](../institutions.md), repeated contracting, atomic replacement, participant entry and exit. | Verify both [one-day and one-fill controls](library.md). Include insolvency, loss of a mandate and live replacement with an outstanding order. |
| M10.5e ✓ | [Series, interval flows, distributions and scoped evidence](../series.md). | Compare incremental results with full replay. Verify a missing period, mid-period entry, an observation delay and a denied researcher view. |
| M10.5f–g ✓ | Both integrated workloads, interventions, substitutions, research claims, costs and independent architecture review. | Run a ten-year economy and a full trading day at the target population. Vary density and horizon separately. Compare the first affected decision, accounting, path evidence and distributional conclusions. Close findings before UX1.6. |

A 100,000-client declaration is a target workload. No performance number
is implied. Exercise the market with tiny populations first. Independent
opportunities, a common factor and fully actor-specific repricing require
different scheduling work. Report the exact economic and visibility
contracts alongside costs. The two drafts are deliberately small reference
models. Extend the production case through repeated default and recovery,
and the exchange through delayed settlement and cancellations before exit.

## Checks available now

From the repository root with Python 3.10 or later, run

```sh
python -B docs/language/check.py
python -B docs/design/economies/check.py
```

The second command combines the overlay with the published grammar in
a temporary file. It checks every draft production on a successful
parse, accepts the three programs and existing Edition 1 examples,
and exercises contextual names and malformed syntax. It does not check
types, permissions, law availability, numerical behaviour or execution.
The original [release probe](../../benchmarks/circulation.md) remains the
independent reference for the first implementation slices.
