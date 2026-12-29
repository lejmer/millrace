# Millrace

Millrace is a programming language for modelling economic systems. You can
import a model into separate experiments and hypotheses, or keep a small
study in a single `.mr` file. Use the command line to compare rules, test
predictions against data, or simulate how decisions play out over time.

Millrace is under development. The [Rust API](crates/millrace) also lets
you define how a system evolves and run coupled experiments.

[Run a year in Sundvik](examples/sundvik/README.md) with 10,000 residents,
two lenders and a continuous equity market. The CLI loads the imported modules
and runs the source calendar directly. Compare payroll credit policies
and test a spending forecast against separate simulated years. Try the
[household decision](examples/sundvik/households/consumption.mr) independently,
then swap that model for one population with `RentBuffer`. See
[adaptive expectations](examples/dynamics/expectations.mr) for a model
whose state advances on a survey clock.

[Run a ten-year economy or a trading day with 100,000 clients](examples/README.md#run-the-integrated-economies)
and [compare the policy experiments](docs/benchmarks/sustained.md).

[Select a model computation](examples/probability/README.md), bind open inputs
and interpret the same graph as a derivative or a normal law. The
[probability modules](stdlib/README.md#probability) support comparisons
of shared and independent draws with an exact finite reference.

## Learn the CLI

After [building the CLI](#try-the-text-compiler), run these from the repository root.
Use `-h` for a flag reference and `--help` for worked examples.

```sh
target/release/millrace help
target/release/millrace check examples/research/credit.mr
target/release/millrace inspect examples/research/credit.mr Credit
target/release/millrace run examples/research/credit.mr Credit funds=5 reserve=1
```

The bank lends when funds exceed the reserve. Try changing `funds` to `1`.
Use `check -v` to find named studies and models. For simulations, start
with the [funding, market and economy walkthrough](examples/README.md#follow-a-simulation).
**Try next** points to simulation help for dynamic declarations.
Examples printed by the CLI use `millrace` as the executable name.
If it isn't on your PATH, use `target/release/millrace` as above.

## Try the text compiler

How does lot size affect what a fund buys? The
[rebalancing model](docs/language/examples/rebalancing.mr) compares
trading one share at a time with trading in lots of two.

Install Rust with [rustup](https://rustup.rs/). It selects the
[toolchain pinned by the project](rust-toolchain.toml). From the
repository root, build the CLI and run the experiment.

```sh
cargo build --locked --release -p millrace-cli
target/release/millrace study docs/language/examples/rebalancing.mr LotSizeEffect
```

The fund wants to spend SEK 48. At SEK 25 per share, it can buy one
share. A two-share lot costs SEK 50, so the order falls to zero.
The warning `MR-W001` is expected. Lot size changes the order but
leaves the fund's target amount unchanged.

Does a larger lot always mean fewer shares?
[Find a counterexample](examples/README.md#find-a-counterexample)
or [follow the order through settlement](examples/README.md#follow-the-funds-order).

To edit this experiment visually, start [Studio](examples/README.md#inspect-a-run-and-edit-the-model)
with Python 3 and Tk. Choose **Run study**, then **Evidence** to see
the inputs and premises. Select a diagnostic location to inspect the source.

```sh
python -B clients/python/studio.py --study LotSizeEffect
```

For a smaller example of unit checking, [evaluate a diffusion term](examples/README.md#check-the-units-of-a-diffusion-term).

## Compare a policy and test a prediction

```sh
target/release/millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json --explain
target/release/millrace research examples/research/credit.mr
```

The first report separates a change in the credit ceiling, the bank's
decision and the day's outcomes. The second separates model verification
from predictive evidence. Use `--format json` for automation or
[save analytical tables](docs/design/datasets.md) with `-o DIR`.
[Evaluate a replacement](examples/README.md#evaluate-a-household-substitution)
on the same random draws.

## Documentation

- [Whole-system architecture review](docs/reviews/pre-m11.md) and [dependency boundaries](docs/design/architecture.md#ar08-rust-workspace-boundaries)
- [Worked examples](examples/README.md) for studies, simulations, [daily series](examples/README.md#export-daily-series), [production and credit](examples/README.md#run-a-bakery-and-a-credit-desk), [managed books](examples/README.md#replace-quotes-and-fill-an-order), [settlement archives](examples/README.md#archive-settled-trades), data export, and the editor
- [Language guide](docs/design/syntax.md), [sample programs](docs/language/examples), and [Edition 1 specification](docs/language/README.md)
- [Standard library](stdlib/README.md), [time and finance](stdlib/README.md#time-and-finance) and [build instructions](docs/xtask.md#build-and-check-the-standard-library)
- [Command-line guide](docs/design/cli.md) and [language server](docs/design/frontend.md#implemented-interfaces)
- [Rust examples](crates/millrace/examples) and [Python client](docs/design/host.md)
- [Numerical methods](examples/numerics/README.md) and [sampling and solver rules](docs/language/numerics.md)
- [North pricing and forecasting study](examples/north/README.md) and [point-in-time inputs](docs/language/empirical.md)
- [Empirical design decisions](docs/design/empirical-language.md) and [qualification review](docs/reviews/m106.md)
- [Implementation status](docs/implementation.md#milestones) and [roadmap](docs/roadmap.md)

## Development

Run the workspace tests and check formatting from the repository root.

```sh
cargo xtask stdlib
cargo test --locked --workspace
cargo xtask fmt --check
```

See [Repository tasks](docs/xtask.md) for formatting instructions and
[Architecture](docs/design/architecture.md) for the workspace layout.
