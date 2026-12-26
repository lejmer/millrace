# Millrace standard library

The files here are the normative Edition 1 sources. Import modules by name.

| Module | Exports |
| --- | --- |
| [std.finance](std/finance.mr) | Financial dimensions, units, quantities and account handles |
| [std.random](std/random.mr) | Probability predicates and Bernoulli, Pareto and Normal sampling functions |

The [fund](../docs/language/examples/rebalancing.mr) and [trader](../docs/language/examples/samplers.mr)
programs show both modules in use.

## Building

From the repository root, run `cargo xtask stdlib` to build the toolchain
and check the sources. Add `--release` for the optimised build. The task
uses the same progress display and diagnostics as `millrace check`.

Add a module as `stdlib/std/name.mr` with header `module std.name;`.
Cargo watches this directory, including additions and removals. Keep
runnable programs in [examples](../docs/language/examples). If a change
affects a grammar witness, regenerate the parser fixtures with
`python -B docs/language/mutations.py --write`.

## What is reused

- The compiler embeds source text for diagnostics and navigation. Each
  process shares immutable pre-parsed declarations across workspaces.
- Closed modules can also supply prechecked, typed function and predicate
  bodies. The compiler links only the ones the program reaches. Each
  program still gets its own symbols, source locations and execution plan.
- Generic declarations such as `Money` specialize with the caller's types.
  Modules with imports, constants, model checks or extra specialised
  callees currently use normal semantic binding. Invalid modules retain
  source diagnostics. Supplying a module explicitly or editing it disables
  the bundled body cache for that document.
- Cargo stores intermediate artifacts privately under its build directory.
  No generated files need to be committed or distributed with the CLI.
