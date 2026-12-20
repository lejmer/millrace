# Working on Millrace

Read the [performance and Rust architecture rules](docs/design/performance.md)
before designing, implementing or reviewing code. P01–P09 are binding from
the first prototype. Treat CPU work, memory growth and allocation behaviour
as part of correctness.

- Preserve the [framework axioms](docs/design/axioms.md) and
  [execution semantics](docs/design/execution.md). Consult the relevant
  [graph](docs/design/graph.md), [expression](docs/design/expressions.md)
  and [assumption](docs/design/assumptions.md) specifications before changing
  those parts of the system.
- Keep symbolic analysis and GUI work outside numerical execution. The Rust
  engine must remain usable headlessly by clients written in other languages.
- For performance-sensitive work, follow P09. Report scaling, release-build
  measurements, replay checks and any gaps. Never claim a speedup from a
  change in the economic workload.
- If a design conflicts with a rule, call out the conflict and resolve it
  explicitly. Keep the detailed rules in their design document.

During the initial proof of concept, commit directly to `main` when asked
to publish changes. Introduce feature branches and pull requests after the
proof of concept. Leave CI for a later stage.
