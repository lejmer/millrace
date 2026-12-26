# Millrace

Millrace is a programming language for modelling economic systems. You write
a model and the questions you want to ask about it in the same `.mr` file.
Use Millrace to find out when a decision changes, compare the effects of
different rules, or look for counterexamples to a hypothesis.

Millrace is under development. The command-line tool runs static studies
and dynamic simulations. The [Rust API](crates/millrace) also lets you
supply evolution laws and run coupled experiments.

## Try the text compiler

Does doubling the number of shares per lot always make a fund buy fewer
shares? The [rebalancing example](docs/language/examples/rebalancing.mr)
models a fund that buys only whole lots when the market is open.

```text
def lot_cost = price_b * lot_size;
def whole_lots = floor(purchase / lot_cost);
def buy_lots = if venue_open then whole_lots else 0;
def buy_shares = buy_lots * lot_size;
```

Install Rust with [rustup](https://rustup.rs/), which selects the
[pinned Rust version](rust-toolchain.toml). From the repository root,
build the CLI and run the experiment with one and two shares per lot.

```sh
cargo build --locked --release -p millrace-cli
target/release/millrace study docs/language/examples/rebalancing.mr LotSizeEffect
```

```text
  Experiment    LotSizeEffect
                research.rebalancing

  Scenario      ReferenceFund
  Model         RebalancingFund (fund)

  Intervention
    fund.lot_size    1 share/lot → 2 shares/lot

  Conditions
    fund.return_a    0.004
    fund.venue_open  true

  Results
    Output              Baseline  Treatment    Change
    ─────────────────────────────────────────────────
    fund.adjustment_b  48.00 SEK  48.00 SEK         —
    fund.buy_lots       1 lot      0 lots    -1 lot
    fund.buy_shares     1 share    0 shares  -1 share

  Cases  1  ·  Warnings  1
```

When asset A gains 0.4%, the fund wants to buy SEK 48 worth of asset B.
The dash marks an unchanged amount. At SEK 25 per share, the
fund can buy one share. A two-share lot costs SEK 50, so the fund buys
nothing under the second rule.

The warning `MR-W001` is expected. The fund calculates its desired
purchase (`adjustment_b`) independently of lot size. Only the order
changes when the fund rounds down to whole lots.

Now ask Millrace to look for a counterexample.

```sh
target/release/millrace study docs/language/examples/rebalancing.mr LargerLotsReduceDemand
```

Millrace finds one at `return_a = 0.005`. When asset A gains 0.5%, the fund
wants to spend SEK 60 on B. It buys two shares either way, in two lots
of one share or one lot of two.

Use `--full-names` to expand shortened input and output labels.
Use `--explain` to follow a derivation and `--assumptions` to see the
model's declared premises. For scripts, choose `--format json` for one
document or `--format jsonl` for a stream of events. Both preserve exact
storage values, including the 4800 öre behind 48.00 SEK. See the
[CLI output guide](docs/design/cli.md) for progress and exit behaviour.

The same report and machine formats are available for `check`, `run`,
`eval` and `inspect`. Try the [four compiler examples](docs/design/cli.md#compiler-commands)
to check a module, run the fund, investigate a rank warning and inspect
the plan for one output.

## Discover and test a prediction

When will the [credit desk](examples/research/credit.mr) lend? The
[research manifest](examples/research/credit.json) supplies its reserve
rule and a synthetic dataset. After building the CLI, run these commands
from the repository root. Choose a fresh output name on each run.

```sh
target/release/millrace research examples/research/credit.mr --manifest examples/research/credit.json --assumptions
target/release/millrace research examples/research/credit.mr --manifest examples/research/credit.json --emit target/prediction.mr
target/release/millrace study target/prediction.mr AboveCut
target/release/millrace study target/prediction.mr BelowCut
```

Both studies establish the threshold `funds >= 3` over the five model
cases. One of the twelve held-out observations contradicts the prediction.
The training majority misses five. That difference is too small to
establish an improvement under the declared search correction.
The [research guide](docs/design/research.md) explains how to replay the
failure, change the information cutoff and interpret the JSON evidence.

For long support queries, `study --branches` bounds visits and
`--save` and `--resume` carry the frontier across processes. See
[streaming a support search](docs/design/research.md#streaming-and-restarting-a-support-search)
and [grouped holdouts](docs/design/research.md#dependence-within-independent-groups).

## Follow the fund's order

Run the same model with a 0.5% shock, a one-share lot and a resting
seller. The fund bids for two shares at SEK 25. The seller's older limit
sets the execution price at SEK 24. Watch who needs financing while
the trade is outstanding.

```sh
target/release/millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12
cargo run --locked --release -p millrace --example markets
```

Look for **Input #6** filling trade #0 and **Generated #2** settling it.
Use `-v` to follow the queue links. The [simulation guide](docs/design/cli.md#simulation-reports)
shows how to pause with the loan outstanding and verify replay.
Scripts should select `--format json` or `--format jsonl` and read the
[versioned result](docs/design/cli.md#simulation-data).

The [market guide](docs/design/markets.md) walks through the JSON,
the immediate-settlement control and the Rust auction with a joint price
and quantity. See the [measurements](docs/benchmarks/m6.md) for costs.

## Trace a credit shock

```sh
cargo run --locked --release -p millrace --example economy
```

A bank withdraws a 400-unit credit line. The fund buys two goods instead
of six. Follow production, imports, trade, settlement and consumption in
the [worked example](docs/design/network.md). Compare two replacements
for the fund's demand rule and see why a compatible model can still fail
an intervention test. See the [network measurements](docs/benchmarks/m7.md)
for the costs of rewiring and aggregation.

## Try a population

A factory announces one shift to twelve workers. Each worker receives
a private assignment, tracks hours and reports back to the office.
The [source](docs/language/examples/population.mr) uses a shared demand
draw and independent overtime. Change `count 12` to scale the workforce.

```sh
target/release/millrace simulate docs/language/examples/population.mr --manifest examples/dynamics/population.json --through 0 -o shifts
```

The report shows names such as `workers[3].clock.worked`. Join
`shifts/actors.parquet` to `states.parquet` by `actor_id`, then to
`final_state.parquet` by `state_id`. See [population rules](docs/language/models.md#m9-fixed-populations)
and the [100,000-member comparison](docs/benchmarks/population.md).

## Try a dynamic simulation

A lender sends an offer when its capacity reaches SEK 40. Can the fund
draw the loan before the 16:00 check? Run the [text model](examples/dynamics/funding.mr)
and compare three timing rules in Rust.

```sh
target/release/millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/funding.json --through 57720
cargo run --locked --release -p millrace --example dynamics
```

With a one-minute delay the shortfall is zero. A two-minute delay leaves
a SEK 40 shortfall even though the loan posts in the same batch. Moving
the check one batch later brings the shortfall back to zero. See
[dynamic runs](docs/design/dynamics.md) for checkpoints, stochastic
processes and the distinction between posting and disclosure.

### Save analytical tables

Choose a new directory with `-o` for Parquet tables and a manifest.
The same option works for `check`, `run`, `eval`, `inspect`, `study`,
`research`, `compare` and `simulate`.

```sh
target/release/millrace simulate examples/dynamics/circulation.mr --through 259199 -o results
target/release/millrace research examples/research/credit.mr -o discovery
```

Open `results/payments.parquet` directly in Python or DuckDB. Add
`--output-format csv` for CSV. The [dataset guide](docs/design/datasets.md)
explains projection, units, checksums and checkpoint continuation.

### Follow ten years of wages and spending

A [firm and household](docs/language/examples/turns.mr) pay each other
every twelve hours. One `start` triggers the first wage. Each handler
chooses an amount from its own balance and sends the next turn along
a named link. The [manifest](examples/dynamics/turns.json) pins account
grants and run settings. Run three days with all details, then 3,650
days with a preview.

```sh
target/release/millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns.json --through 259199 -v
target/release/millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns.json --through 315359999
```

The second run ends with SEK 9 at the firm, SEK 1 at the household and
one wage pending. The [paired experiment](docs/benchmarks/circulation.md)
shows how changing household spending can lower the firm's next wage.
The [release comparison](docs/benchmarks/turns.md) checks both policies
against the original [numeric control](examples/dynamics/circulation.mr).
To declare the owners, accounts and mechanism roles in source, run
[payroll](docs/language/examples/owners.mr) with two named external deliveries.

```sh
target/release/millrace simulate docs/language/examples/owners.mr --manifest examples/dynamics/owners.json --through 43200 -v
```

The firm pays 3 SEK. The family has less than its regular spending
amount of 4 SEK, so it pays 1 SEK back. Check the [singleton rules](docs/language/models.md#m7-singleton-actors)
for grant validation and the boundary between source and run configuration.

The [M10.5 language and IR design](docs/design/economies/README.md)
includes draft programs for a production economy and stock market.
Those drafts require language extensions planned for M10.5.

For large simulations, see the [dynamic plan guide](docs/design/hardening.md)
for stable keys, settlement after grant expiry, bounded observation
windows, equation units and independent process steps. Regenerate older
checkpoints with the updated manifests. See the [measurements](docs/benchmarks/m65.md)
for the costs of full history and selected observation.

## Compare execution paths

```sh
cargo run --locked --release -p millrace --example scaling
cargo run --locked --release -p millrace --example distributed
```

The first example compares the fund decisions across the portable VM,
linked Rust kernels, optimised plans and parallel workers. The second
starts separate worker processes, checkpoints two stochastic replicas
and checks their settlement against serial execution. See the
[execution guide](docs/design/scaling.md) for shared memory limits,
uneven workloads, resident workers and durable publication. The
[release measurements](docs/benchmarks/m9.md) and [review follow-up](docs/benchmarks/m9-followup.md)
compare throughput, memory use and transfer size.

## Inspect a run and edit the model

Build the release CLI as above. With Python 3 and Tk, launch the
[study editor](clients/python/studio.py) from the workspace root.

```sh
python clients/python/studio.py
```

Choose **Run & compare**, select record 8 and click **Explain selected
record**. Change the `buy_lots` definition to use `if !venue_open`, apply
the edit and run again. Record 7 shows where the proposed purchase
changes. Playback speed affects the display only.

The [host guide](docs/design/host.md) covers the Python and Rust clients,
`millrace host`, `millrace compare`, participant permissions, persistent
recovery, retry IDs, run release and the editor protocol. The
[host measurements](docs/benchmarks/m10-followup.md) cover observation,
participant lookup and explanation latency.

## Documentation

- [Language guide](docs/design/syntax.md) and [example programs](docs/language/examples)
- [Edition 1 language specification](docs/language/README.md)
- [Rust examples](crates/millrace/examples) for settlement, funding, and replay
- [Language server and editor support](docs/design/frontend.md#implemented-interfaces)
- [Implementation status](docs/implementation.md#milestones) and [roadmap](docs/roadmap.md)

## Development

Run the workspace tests and check formatting from the repository root.

```sh
cargo test --locked --workspace
cargo xtask fmt --check
```

See [Repository tasks](docs/xtask.md) for formatting instructions and
[Architecture](docs/design/architecture.md) for the workspace layout.
