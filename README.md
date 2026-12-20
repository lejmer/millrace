# Millrace

Millrace is a proposed Rust framework for simulating economies and markets.
The research question is how local decisions, contracts and constraints interact
across markets to produce observable behaviour.

Start with the [design axioms](docs/design/axioms.md). They define what a model
must declare, what a run must preserve and how a researcher can trace a result
back to its assumptions.

The project is in the design phase. The simulation engine will run headlessly.
A separate client in any language should be able to explore the graph, replay
events and compare experiments through a versioned interface.
