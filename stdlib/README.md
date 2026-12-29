# Millrace standard library

The files here are the normative Edition 1 sources. Import modules by name.

## Probability

Import the distributions used by the program. A parent module contains
shared definitions. Its children are ordinary file modules with their
own imports and public interfaces.

| Module | Public use |
| --- | --- |
| [std.random](std/random.mr) | Validate inputs with `probability` and `open_unit`. |
| [std.probability](std/probability.mr) | Compare values and intervals with `approx_equal` and `compare_interval`. The prelude provides `EvidenceStatus`. |
| [std.probability.bernoulli](std/probability/bernoulli.mr) | Sample a Boolean with `bernoulli(p = p)`. |
| [std.probability.pareto](std/probability/pareto.mr) | Sample with `pareto(scale = s, shape = a)`. |
| [std.probability.normal](std/probability/normal.mr) | Sample with `normal(mean = m, deviation = s)`. Interpret an affine projection via `NormalLaw` to obtain a `Normal` result. |
| [std.probability.finite](std/probability/finite.mr) | Construct a weighted `Space` with `coin` or `product`, evaluate observables and compare exact masses. |
| [std.transforms.fourier](std/transforms/fourier.mr) | Compute a discrete transform with `fourier_transform` or `fft`. |

For a sampler in a `sample` declaration the engine supplies the named
innovations. An ordinary call must supply them explicitly. The
[trader scenario](../docs/language/examples/samplers.mr) imports three
families together. The [market model](../examples/probability/market.mr)
selects an analytic interpretation before evaluating the spread.

Put each family's sampler, result type and interpretation in the same
module when available. Use a snake_case module and sampler, a PascalCase
result type and the suffix `Law` for the mapping. A sampler alone makes
no claim about analytic support. Keep the public spelling consistent
across the API, examples and diagnostics.

Use methods for operations on a particular distribution. A normal value
and a rational-valued finite space can both answer `x.mean()`. The
receiver determines which method to call. Name the other arguments,
for example `x.corr(other = y)` or `x.pdf(value = price)`. Symmetric
operations that construct or compare spaces remain free functions such
as `product(left = x, right = y)` and `equivalent(left = x, right = y)`.
Use `space.expectation(context = config, observe = f)` and
`space.var(observe = g)` for a general finite observable. The direct
`mean`, `pmf` and `log_pmf` methods require rational outcomes.

## Building

From the repository root, run `cargo xtask stdlib` to build the toolchain
and check the sources. Add `--release` for the optimised build. The task
uses the same progress display and diagnostics as `millrace check`.

Each path component becomes one part of the module name. For example,
`stdlib/std/probability/normal.mr` declares `module std.probability.normal;`.
A shared parent such as `std.probability` lives in a sibling file
`stdlib/std/probability.mr`. No parent source is required solely to
create a directory. The build, task runner and syntax tests discover
sources recursively. Cargo watches additions and removals. Keep
runnable programs in [examples](../docs/language/examples). If a change
affects a grammar witness, regenerate the parser fixtures with
`python -B docs/language/mutations.py --write`.

## What is reused

- The compiler embeds source text for diagnostics and navigation. Each
  process shares immutable pre-parsed declarations across workspaces.
- Closed modules can also supply prechecked, typed function and predicate
  bodies. The compiler links only the ones the program reaches. Each
  program still gets its own symbols, source locations and execution plan.
- The build checks dependent procedures against the complete library.
  Workspaces with exactly the shipped standard modules can reuse a clean
  check. Replacing, adding or removing a standard module disables that
  reuse. Explicit files always go through normal source checks, including
  during `cargo xtask stdlib`.
- Generic declarations specialize with the caller's types. Reached
  dependent procedures still bind in the workspace. Constants, model and
  mapping checks, warnings and errors keep their source locations.
- Cargo stores intermediate artifacts privately under its build directory.
  No generated files need to be committed or distributed with the CLI.
