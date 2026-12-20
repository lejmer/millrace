# Millrace

Millrace is a proposed Rust framework for simulating economies and markets.
The research question is how local decisions, contracts and constraints interact
across markets to produce observable behaviour.

The [implementation plan](docs/implementation.md) starts with one fund
decision and defines three milestones for the proof of concept. It includes
[acceptance cases](docs/fixtures/rebalance.csv) for the first Rust example.

Start with the [design axioms](docs/design/axioms.md). They define what a model
must declare, what a run must preserve and how a researcher can trace a result
back to its assumptions.

The [executable graph specification](docs/design/graph.md) defines mechanisms,
typed ports, state changes and information delivery. Its settlement example
shows how event ordering can change a fund's ability to pay.

The [mathematical expression specification](docs/design/expressions.md)
defines how to evaluate and analyse those mechanisms. It derives the return
in one asset that triggers a whole-lot order in another.

The [assumption system](docs/design/assumptions.md) defines how to resolve
model rules, detect contradictions and find minimal sets of premises for a
claim. It uses the same order to distinguish a necessary condition from a
premise used in one derivation.

The [execution semantics](docs/design/execution.md) specify how continuous
processes, discrete events and simultaneous decisions interact. A funding
example shows when a loan arriving at a deadline counts towards payment.

The [architecture contract](docs/design/architecture.md) defines the Rust
implementation boundaries. A strongly typed Model IR compiles to a shared
execution plan. The first backend is a vectorised bytecode VM. A future
native backend consumes the same plan under the same runtime rules.

The [performance and Rust architecture rules](docs/design/performance.md)
are binding from the first prototype. They define how to separate model
analysis from execution, scale to large populations and verify performance
without changing economic outcomes.

The project is in the design phase. The simulation engine will run headlessly.
A separate client in any language should be able to explore the graph, replay
events and compare experiments through a versioned interface.
