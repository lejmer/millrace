# Preparing dynamic plans for composition

## M6.5a Stable identities

Names of actors and routes are persistent model keys. Validation hashes their
UTF-8 spellings to typed 64-bit IDs, rejects collisions and stores the mapping
beside dense plan slots. Renaming declares a new identity. A claim, process
or order ticket needs an explicit permanent numeric `key`, unique within
its kind. Accounts retain the provider scope and serial. Never reuse a
retired key. See [live replacement and migration](network.md).

Driver `scope` (default zero) and `key` identify an independent stream.
They must be unique together across a scenario. The owner slot controls
permission only. Coupled streams retain their explicit common factors.
Generated messages derive their occurrence from the parent occurrence
and revision, stable origin and destination and action `key` (default zero).
Parallel sends to the same destination require distinct keys. Guard
crossings use the process key and crossing count. Trade notices also use
the two ticket keys and fill time. Dense IDs still index histories and
trace sites within the pinned plan. Regenerate earlier checkpoints after updating manifests. The current
solver digest uses v4. The refinement class uses v2.

Run `cargo test --locked -p millrace --test processes` to check observation
insertion, actor and route permutation and ambiguous parallel edges.

## M6.5b Contract continuity

A grant authorizes new commitments only during its validity interval.
A filled trade carries its own settlement authority. Restore checks all
three grants at fill time. Clearing and retries use the original terms,
collateral and recipients. Expiry allows withdrawal of a resting order
but prevents a new match, amendment or unrelated payment.

Opening non-loan claims require live grants at inception. Literal settlement
endpoints refer to the pinned claim and must pass the exact amount, direction,
owner or delegate and single-use checks. Executable account expressions,
historical handles and balance queries still require current permissions.
The parties to a drawn loan may repay, classify default, recover or write
off debt after expiry. Interest increases exposure and requires live grants.
Replacing a role leaves existing parties, grants and obligations intact.

Run `cargo test --locked -p millrace --test markets` to exercise expiry
between matching and settlement, duplicate clearing after a restart and
a forbidden increase in exposure after partial repayment.

## M6.5c Compact event storage

`Payload` exposes copied fields through `get` and `iter`. Empty, scalar,
payment and trade messages fit inline. Other shapes use an owned vector.
Serde preserves the typed sequence on the wire. Trace spans store
timestamp, delivery, route and sequence once for adjacent effects from
one delivery. `Run::trace()` returns a borrowed view with linear iteration
and constant-time length and last record. CLI output retains the original
flat event schema. The current checkpoint layout uses `MRDYN005`.

The dynamics tests bound cell sizes and round-trip all layouts.
The dynamics and market benchmarks cover retained bytes and replay.

## M6.5d Observation and replay

`scenario.retention` defaults to `"Full"`. To bound research history use
`{"Required":{"archive":[1],"trace":false}}`. Here only route 1 has a full
inspectable inbox. Asking for an unarchived inbox fails explicitly.
The compiler visits guards, kernel inputs and every action operand.
Samples need only the current batch. Presence and latest reads retain
at most two prior deliveries to detect ambiguous ties. Accumulations
retain the widest requested lookback, capped by validity. Combining
uses takes their union. Expired windows drain even when the route is
idle. The expiry heap is rebuilt from committed history at restore.

Turning tracing off discards the diagnostic trace and market decisions
except for current solutions. Trades and obligations remain durable.
By default the checkpoint contains all trades. With the optional
[trade archive](trade-archive.md) the checkpoint contains outstanding
trades and verified references to settled history.
Custom evolution laws that declare arbitrary history still retain it.
A selected archive and a burst of messages inside a live window can
grow with workload. The retention policy is pinned to each checkpoint.

## M6.5e Joint equation units

Constraint `unit` covers the sum and right side. Each coefficient is
dimensionless unless its variable has an explicit entry in
`coefficient_units`. The checker balances the powers of each currency
and instrument independently, treating a price as currency per share.
For example a slope in shares per price times a price yields shares.
Algebraically equivalent products cancel. A currency and an instrument
with equal slot numbers are different bases. Duplicate, absent or
unused variable references fail before solving. The solver still uses
the original integral coefficients and exact grid. The author selects
minor units and increments. There is no implicit exchange or rounding.

Run `cargo test --locked -p millrace --test markets` for the working
auction and the wrong currency, asset, denominator and right-hand units.

## M6.5f Integration groups

Lowering packs weakly connected components of state links into dense
ranges. Even a one-way corrector needs its neighbour's predictor.
Sharing addressed noise alone leaves step selection independent.
A component uses its smallest maximum step and halves on a rejected
trial. The reduced limit holds for the rest of the prefix.

Before solving, bracket armed monotone guards against their anchors.
Advance all remaining guarded components together, tick by tick,
until the earliest hit or the bracketed boundary. Independent groups
advance to this common time. Publish simultaneous hits in plan order.
The next queued event and the requested horizon are hard limits.

For cancellation, one prefix spans at most 1,024 times the shortest
declared group step. If adaptive subdivision would exceed 1,024 accepted
steps in a group, rewind and retry once over 1,024 ticks. A veto or
failure restores every value, guard latch and custom history length.
There is no history copy. The work limit counts public transitions.
Accepted and rejected step counts describe the committed integration.
Coordinate trials include every proposed component member, even during
a budget retry. Anchor probes are separate from solver trials.

Time partitions can change approximations. Compare
errors on a pinned path and use identical horizons for exact replay.
Run the process tests and the dynamics benchmark for controls.
