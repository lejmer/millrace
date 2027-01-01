# Working on Millrace

Read the [architecture contract](docs/design/architecture.md) and
[performance rules](docs/design/performance.md) before designing, implementing
or reviewing code. AR01–AR09 and P01–P09 are binding from the first prototype.
Treat CPU work, memory growth and allocation behaviour as part of correctness.

- Apply [AR02](docs/design/architecture.md#ar02-one-language-many-frontends)
  and the [language design](docs/design/language.md) to every model feature.
  Keep the semantics expressible as shared semantic IR through any frontend. Preserve
  the identities of definitions and individual uses for diagnostics and
  generated programs. The Rust API is the first frontend. Syntax and parser
  work are outside M1–M3.
- Follow AR08 from the first implementation. Put each capability in its
  designated crate as soon as it has working code. Do not combine components
  temporarily or create empty crates for future work.
- Follow the [Millrace naming conventions](docs/design/language.md#naming-millrace-declarations)
  in library code, examples and fixtures. Reserve the `Model` suffix for
  `model` declarations.
- Design Millrace APIs [from the call site](docs/design/language.md#parameter-names-at-the-call-site).
  Default to named parameters. Use `pos` only when the function name and
  position make the role obvious. Review callbacks and examples too.
- Format Millrace fixtures inside Rust strings like standalone examples.
  Use spaces around operators and after commas and colons, separate logical
  blocks with blank lines and put multiline arguments on individual lines.
  Check any source replacements in the tests when editing a fixture.
- Apply the [compiler naming rules](docs/design/architecture.md#compiler-naming-rules).
  Make the representation and scope of each guarantee visible at call
  sites. Name pass functions by their action and subject or destination.
- Put Millrace packages under `crates/`. Keep repository tasks in `xtask/`
  and reusable development tools under `tools/`.
  Keep `lib.rs` and parent modules thin.
  Use `name.rs` with `name/child.rs` for nested modules. Avoid `mod.rs`.
  Use the repository toolchain pin and inherit workspace package settings.
- Keep Model IR, Expression IR and Assumption IR independent of the passes
  that analyse them. Symbols own type representation. The type checker
  owns compatibility. Perform semantic analysis on lowered semantic IR
  and keep derived facts in separate tables linked to the authored premises
  and guards. Preserve separate expression and output identities.
- Follow the [two lowering stages](docs/design/architecture.md#two-lowering-stages).
  Execution lowering accepts validated selections only. Keep the plan and
  mutable run state separate. Implement the vectorised bytecode VM first. A future native
  backend must consume the same plan through the same kernel contract.
  The runtime alone controls scheduling, random draws and economic commits.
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

Keep files under `docs/` in topic directories. Put contributor guides and
project plans in `docs/contributing/`.

Use the [implementation plan](docs/contributing/implementation.md) to identify the next
unfinished step and its acceptance checks. Update it when a milestone ships.
Keep AR08, the README, examples and affected design documents in sync
with workspace ownership, public APIs and implemented capabilities.

Use feature branches and pull requests. Before opening **every** pull request,
run [`cargo xtask fmt`](docs/contributing/xtask.md) from the repository root, review the
diff and include the formatting changes. Run `cargo xtask fmt --check` on
the final tree and resolve any failures before opening the PR.
Keep the [Linux and Windows checks](docs/contributing/ci.md) green on pull requests
to `develop` and `main`.
