# Millrace examples

Start with [ten things you can do with Millrace](tour/README.md).
Each study includes a command, a result to check and a deliberate
mistake you can make to see how the tool responds.

## Run the examples

Run commands from the repository root. To use the CLI from this checkout,
replace `millrace` at the start of a command with
`cargo run --locked --release -p millrace-cli --`.

For repeated use or for the Python and PowerShell examples, install the
CLI with Cargo. Make sure Cargo's binary directory is on `PATH`.

```sh
cargo install --locked --path crates/millrace-cli
millrace help
millrace check examples/research/credit.mr
millrace inspect examples/research/credit.mr Credit
millrace run examples/research/credit.mr Credit funds=5 reserve=1
```

Use `-h` for a short list of options or `--help` for worked examples.
Choose a fresh path for each export or checkpoint. Some examples save
results under `target/`. Create that directory if it doesn't exist.

## Find a starting point

```sh
millrace check docs/language/examples/rebalancing.mr -v
millrace help study
millrace help compare
```

Look for **Try next**. Use `inspect` on a model to see which values you
need for `run`, or choose a named study to use its declared inputs.
In the following examples, `--out` selects a model output and `-o DIR`
saves tables. For `emit`, `-o FILE` saves editable source.

| Task | Examples |
| --- | --- |
| Run the integrated economies | [Ten years of production and a full trading day](#run-the-integrated-economies) |
| Explore other models | [Numerical methods](numerics/README.md), [probability](probability/README.md), [pricing and forecasting](north/README.md) |
| Check units | [Evaluate a diffusion term](#check-the-units-of-a-diffusion-term) |
| Test a model | [Compare lot sizes](#compare-lot-sizes), [find a counterexample](#find-a-counterexample), [test a prediction](#discover-and-test-a-prediction) |
| Simulate a market | [Simulate arrivals](#simulate-order-arrivals), [follow an order](#follow-the-funds-order), [check a funding deadline](#check-a-funding-deadline), [trace a credit shock](#trace-a-credit-shock) |
| Model households and firms | [Run payroll](#run-payroll), [track wages and spending](#follow-ten-years-of-wages-and-spending), [schedule a shift](#schedule-a-shift) |
| Work with results | [Read a report](#read-a-study-report), [save tables](#save-analytical-tables), [edit a model](#inspect-a-run-and-edit-the-model), [compare execution paths](#compare-execution-paths) |

## Run a full year with 10,000 residents

[Sundvik](sundvik/README.md) connects payroll, pensions, rent, food production,
retail, taxes, working capital and a stock exchange on a microsecond grid.
The [economy](sundvik/sundvik.mr) connects the actors. The
[experiments](sundvik/experiments.mr) select contracts, schedules and
observations. The [hypotheses](sundvik/hypotheses.mr) test individual rules.

```sh
millrace study examples/sundvik/hypotheses.mr RentComesFirst
millrace simulate examples/sundvik/experiments.mr
millrace compare examples/sundvik/experiments.mr PayrollBridge
millrace compare examples/sundvik/experiments.mr RentBuffer
```

The [Python companion](python/sundvik/README.md) demonstrates independent
account reconciliation and forecasting from exported data.

## Advance a model on a clock

In [expectations.mr](dynamics/expectations.mr), one survey advances two
instances of an adaptive inflation forecast. Both start at 2% and observe
6%. The faster estimate moves halfway to the observation each day, the
slower one a quarter of the way. After two days expect 5% and 3.75%,
with the recorded prior forecast still at 4% (up to floating-point rounding).

```sh
millrace simulate examples/dynamics/expectations.mr --through 172800
```

Read [how nested models work](../docs/language/models.md#nested-models-and-clocks)
for the difference between selecting a value and advancing a state.

## Follow a simulation

Choose the question first. `inspect` can show inputs to a standalone model.
For scheduled events, start with the source, the job that supplies its clock
and an inclusive stopping tick. Jobs can live beside the source or elsewhere.

**Did the fund meet its deadline?** Compare the records at tick 57600
with the closing balance. Follow the payments with `-v`.

```sh
millrace simulate examples/dynamics/funding.mr --through 57720
```

**When did the trade settle?** Read the trade's fill and settlement
times separately. This job uses a different clock and needs an explicit manifest.

```sh
millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12
```

**Which decision changed first when credit tightened?** Look for the first
difference and the output metric. Omitting both `--for` and `--through` here compares one
period. Use the paired result to describe this run. Estimating uncertainty
requires more independent pairs.

```sh
millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json --explain
```

## Check the units of a diffusion term

The [diffusion example](../docs/language/examples/diffusion.mr) uses a
quarter-year step, annualised volatility of 20% and a fixed standard
normal draw of 1.5. Inspect the units before and after multiplication.

```sh
millrace eval docs/language/examples/diffusion.mr sigma
millrace eval docs/language/examples/diffusion.mr dw
millrace eval docs/language/examples/diffusion.mr shock
```

The Brownian increment `dw` is 0.75 in square-root years. Volatility
`sigma` carries the inverse unit. Their product is dimensionless and
approximately 0.15. Try replacing `sigma * dw` with `sigma * dt` in a
copy. The remaining half power of time causes a compile-time type error.

## Compare probability calculations

The [probability experiment](probability/README.md) compares shared and
independent draws, computes a path maximum exactly and prices the same
payoff through several execution paths. It includes a release benchmark.

## Studies and predictions

### Compare lot sizes

The [rebalancing model](../docs/language/examples/rebalancing.mr) rounds
the fund's purchase down to whole lots and skips the order if the market
is closed.

```text
def lot_cost = price_b * lot_size;
def whole_lots = floor(purchase / lot_cost);
def buy_lots = if venue_open then whole_lots else 0;
def buy_shares = buy_lots * lot_size;
```

Run the experiment with one and two shares per lot.

```sh
millrace study docs/language/examples/rebalancing.mr LotSizeEffect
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

### Find a counterexample

Does doubling the lot size always reduce the number of shares the fund
buys? Ask Millrace to search for a return on asset A that disproves
that claim.

```sh
millrace study docs/language/examples/rebalancing.mr LargerLotsReduceDemand
```

Millrace finds a counterexample at `return_a = 0.005`. When asset A
gains 0.5%, the fund wants to spend SEK 60 on B. It buys two shares
either way, in two lots of one share or one lot of two.

### Discover and test a prediction

When will the [credit desk](research/credit.mr) lend? The
[research manifest](research/credit.json) supplies its reserve
rule and a synthetic dataset. Run the research job, then inspect the
assumptions. Generate a module and test the cases on either side of the
lending threshold.

```sh
millrace research examples/research/credit.mr
millrace research examples/research/credit.mr --manifest examples/research/credit.json --assumptions
millrace research examples/research/credit.mr --manifest examples/research/credit.json --emit target/prediction.mr
millrace study target/prediction.mr AboveCut
millrace study target/prediction.mr BelowCut
```

Both studies establish the threshold `funds >= 3` over the five model
cases. One of the twelve held-out observations contradicts the prediction.
Always predicting the most common training outcome gives five errors.
After accounting for the number of predictions tested, the difference
is too small to establish an improvement.
The [research guide](../docs/design/research.md) explains how to replay the
failure, change the information cutoff and interpret the JSON evidence.

See [grouped holdouts](../docs/design/research.md#dependence-within-independent-groups)
for observations that depend on others in the same group.

## Markets and credit

### Simulate order arrivals

[Four traders](../docs/language/examples/arrivals.mr) start at half an
opportunity per second each. After two seconds their rates rise to two
per second. Each opportunity produces a size report. The venue receives
it 25 milliseconds later. This example ends at the tape, before matching.

```sh
millrace simulate docs/language/examples/arrivals.mr --manifest examples/dynamics/arrivals.json --through 5000 -o arrivals
```

The [manifest](dynamics/arrivals.json) uses 1,000 ticks per second.
Try `--through 60000` for one minute and choose another output directory.
Use `-v` for the committed trace. See the [clock rules](../docs/language/models.md#m10-occurrence-clocks)
for fixed opportunities, civil dates and shared shocks.

### Sample a custom order size

[Four traders](../docs/language/examples/samplers.mr) draw a Pareto risk
appetite once. Every second they see a common Normal shock. Each trader
makes an independent Bernoulli decision conditional on that shock and
calls a custom order-size function. Its `uses` clause supplies an integer
roll. To test it directly, call `order_size(large = false, roll = 75)`
and expect five lots before the appetite adjustment.

```sh
millrace simulate docs/language/examples/samplers.mr --manifest examples/dynamics/arrivals.json --through 5000 -o samplers
```

This reuses the order-arrival example's grid and seed. Compare the four
`news` values at the same tick in `state_changes.parquet`. They agree
even when the traders choose different sizes. See the [samplers](../stdlib/README.md#probability)
and [sampling rules](../docs/language/functions.md#f6-innovation-bindings).

### Follow the fund's order

Run the [fund model](../docs/language/examples/rebalancing.mr) with a
0.5% return on A and a one-share lot. The fund bids for two shares at
SEK 25 each. The seller already has an order on the market at SEK 24,
so the trade executes at that price.

```sh
millrace simulate docs/language/examples/rebalancing.mr --manifest examples/markets/fund.json --through 12
cargo run --locked --release -p millrace --example markets
```

In the CLI report, **Input #6** places the order. The seller needs a
loan before **Generated #2** settles trade #0. Use `-v` to follow the
queue links. The [simulation guide](../docs/design/cli.md#simulation-reports)
shows how to pause with the loan outstanding and verify replay.
Scripts should select `--format json` or `--format jsonl` and read the
[versioned result](../docs/design/cli.md#simulation-data).

The [market guide](../docs/design/markets.md) walks through the JSON,
the immediate-settlement control and the Rust auction with a joint price
and quantity. See the [measurements](../docs/benchmarks/m6.md) for costs.

### Replace quotes and fill an order

```sh
millrace simulate examples/markets/quotes.mr --manifest examples/markets/quotes.json --through 60001000 -v -o quotes
```

The [dealer](markets/quotes.mr) posts both sides for 100 shares.
The client buys three at 100.02 SEK. In [this profile](markets/quotes.json)
cash and title settle at the fill and four public reports arrive 50, 200,
500 and 1,000 microseconds later. Reduce the limit to 100.01 to see an
unfilled IOC expire. Inspect `orders`, `trades` and `deliveries` separately.

### Archive settled trades

Use a fresh directory for trade evidence. The following PowerShell
example changes only the fund job's history selection. Run both commands
with the same compiled model and manifest.

```powershell
$job = 'target/fund-archive.json'
python -c "import json; j=json.load(open('examples/markets/fund.json')); j['scenario']['retention']={'Required':{'archive':[], 'trace':False}}; print(json.dumps(j))" | Set-Content -Encoding ascii $job
$dir = Join-Path 'target' ("trades-" + [guid]::NewGuid())
$cut = "$dir.mrc"
$run = @('simulate', 'docs/language/examples/rebalancing.mr', '--manifest', $job, '--through', '12', '--trade-archive', $dir)
millrace @run --pause-after 5 0 --save $cut
millrace @run --resume $cut -o "$dir-results"
```

At tick 5 the checkpoint owns the unpaid trade. Settlement at tick 7
moves its record to the archive. The Parquet trades table still contains
trade #0 with both times. Keep the input files, checkpoint and archive
together. See [recovery and storage costs](../docs/design/trade-archive.md).

### Check a funding deadline

A lender sends an offer when its capacity reaches SEK 40. Can the fund
draw the loan before the 16:00 check? Run the [text model](dynamics/funding.mr)
and compare three timing rules in Rust.

```sh
millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/funding.json --through 57720
cargo run --locked --release -p millrace --example dynamics
```

With a one-minute delay the shortfall is zero. A two-minute delay leaves
a SEK 40 shortfall even though the loan posts in the same batch. Moving
the check one batch later brings the shortfall back to zero. See
[dynamic runs](../docs/design/dynamics.md) for checkpoints, stochastic
processes and the distinction between posting and disclosure.

### Trace a credit shock

```sh
cargo run --locked --release -p millrace --example economy
```

A bank withdraws a 400-unit credit line. The fund buys two goods instead
of six. Follow production, imports, trade, settlement and consumption in
the [worked example](../docs/design/network.md). Compare two replacements
for the fund's demand rule and see why a compatible model can still fail
an intervention test. See the [network measurements](../docs/benchmarks/m7.md)
for the costs of rewiring and aggregation.

## Households and firms

### Run a bakery and a credit desk

```sh
millrace simulate examples/dynamics/production.mr --manifest examples/dynamics/production.json --for 1d -v -o bakery
```

[Management](dynamics/production.mr) requests a loan to fund one shift.
The family earns 3 SEK, receives 1 SEK and buys four units. After tax
and debt service the bakery retains 1 SEK and owes 1 SEK. Inspect
`institutional_events.parquet`, `open_loans.parquet`, `payments.parquet`
and `workshops.parquet` in the output directory.

To test a credit constraint, change `ceiling` from 300 to 200 in a copy
of the [manifest](dynamics/production.json). Supply that copy and a new
output directory. No shift is funded. The family keeps its benefit and
the bank retains 30 SEK. [Service rules](../docs/design/institutions.md)
explain who can use each command and how to interpret the amounts.

### Run payroll

To declare the owners, accounts and mechanism roles in source, run
[payroll](../docs/language/examples/owners.mr) with two named external deliveries.

```sh
millrace simulate docs/language/examples/owners.mr --manifest examples/dynamics/owners.json --through 43200 -v
```

The firm pays SEK 3. The family cannot cover its usual SEK 4 purchase,
so it pays SEK 1 back. Check the [singleton rules](../docs/language/models.md#m7-singleton-actors)
for grant validation and the boundary between source and run configuration.

### Follow ten years of wages and spending

A [firm and household](../docs/language/examples/turns.mr) pay each other
every twelve hours. One `start` triggers the first wage. Each handler
chooses an amount from its own balance and sends the next turn along
a named link. The [manifest](dynamics/turns.json) pins account
grants and run settings. Run three days with all details, then 3,650
days with a preview.

```sh
millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns.json --for 3d -v
millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns.json --for 3650d
```

The second run ends with SEK 9 at the firm, SEK 1 at the household and
one wage pending. The [paired experiment](../docs/benchmarks/circulation.md)
shows how changing household spending can lower the firm's next wage.
The [release comparison](../docs/benchmarks/turns.md) checks both policies
against the original [numeric control](dynamics/circulation.mr).

### Export daily series

Build the release CLI and choose fresh output directories. These jobs
disable trace retention. Both write Parquet by default.

```sh
millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns-series.json --for 3650d --tables series -o target/daily
millrace simulate docs/language/examples/population.mr --manifest examples/dynamics/workday.json --for 1d --tables series -o target/shifts
```

The [circulation job](dynamics/turns-series.json) writes 3,650 daily
closes with two stocks, spending, refusal count and a distribution.
The [Workday experiment](../docs/language/examples/population.mr) records
planned and worked hours for each of twelve workers. Join by period and
member key. Add `--output-format csv` for text. For example, with DuckDB
installed in Python, verify conservation in minor units.

```python
import duckdb

daily = duckdb.sql("""
    SELECT period, sum(integer) AS cash
    FROM 'target/daily/series.parquet'
    WHERE name IN ('family.cash', 'firm.cash')
    GROUP BY period
""")
assert daily.aggregate("count(*), min(cash), max(cash)").fetchall() == [(3650, 1000, 1000)]
```

See [period semantics](../docs/design/series.md) and
[Python host access](../docs/design/host.md#read-period-series).

### Schedule a shift

A factory announces one shift to twelve workers. Each worker receives
a private assignment, tracks hours and reports back to the office.
The [source](../docs/language/examples/population.mr) uses a shared demand
draw and independent overtime. Change `count 12` to scale the workforce.

```sh
millrace simulate docs/language/examples/population.mr --manifest examples/dynamics/population.json --through 0 -o shifts
```

The report shows names such as `workers[3].clock.worked`. Join
`shifts/actors.parquet` to `states.parquet` by `actor_id`, then to
`final_state.parquet` by `state_id`. See [population rules](../docs/language/models.md#m9-fixed-populations)
and the [100,000-member comparison](../docs/benchmarks/population.md).

The [M10.5 language and IR design](../docs/design/economies/README.md)
includes draft programs for a production economy and stock market.
Those drafts require language extensions planned for M10.5.

For large simulations, see the [dynamic plan guide](../docs/design/hardening.md)
for stable keys, settlement after grant expiry, bounded observation
windows, equation units and independent process steps. Regenerate older
checkpoints with the updated manifests. See the [measurements](../docs/benchmarks/m65.md)
for the costs of full history and selected observation.

## Results and tools

### Read a study report

Use `--full-names` to expand shortened input and output labels.
Use `--explain` to follow a derivation and `--assumptions` to see the
model's declared premises. For scripts, choose `--format json` for one
document or `--format jsonl` for a stream of events. Both preserve exact
storage values, including the 4800 öre behind 48.00 SEK. See the
[CLI output guide](../docs/design/cli.md) for progress and exit behaviour.

The same report and machine formats are available for `check`, `run`,
`eval` and `inspect`. Try the [four compiler examples](../docs/design/cli.md#compiler-commands)
to check a module, run the fund, investigate a rank warning and inspect
the plan for one output.

For long support queries, use `study --branches` to limit the number of
branches to visit. Save the search with `--save` and continue it in another
process with `--resume`. See [how to restart a support search](../docs/design/research.md#streaming-and-restarting-a-support-search).

### Save analytical tables

Choose a new directory with `-o` for Parquet tables and a manifest.
The same option works for `check`, `run`, `eval`, `inspect`, `study`,
`research`, `compare` and `simulate`.

```sh
millrace simulate examples/dynamics/circulation.mr --for 3d -o results
millrace research examples/research/credit.mr -o discovery
```

Open `results/payments.parquet` directly in Python or DuckDB. Add
`--output-format csv` for CSV. The [dataset guide](../docs/design/datasets.md)
explains projection, units, checksums and checkpoint continuation.

### Inspect a run and edit the model

Start the [study editor](../clients/python/studio.py) from the workspace
root with Python 3 and Tk. The CLI and editor can answer the same question.

```sh
millrace study docs/language/examples/rebalancing.mr LotSizeEffect --explain
python -B clients/python/studio.py --host millrace --study LotSizeEffect
```

1. Choose **Run study**. The baseline buys one share and the treatment
   buys zero. Open **Evidence** for the inputs and premises. Click the
   warning location to see which recorded amount is independent of lot size.
2. Choose **Simulate to tick 12**. Move to record 8 and choose **Explain record**.
   The simulation uses its own manifest. Its order is for two shares.
3. In the declaration tree, select the definition of `buy_lots` inside
   `RebalancingFund`. Change `if venue_open` to `if !venue_open` and choose
   **Apply edit**. The original source file stays unchanged.
4. Choose **Compare study** for `LotSizeEffect`. In the first changed case
   the baseline arm now buys zero shares. Simulate again to see the first
   divergence at record 7. Playback speed affects the display only.
5. Choose **Save source** and use a new file such as `target/revised.mr`.
   Reproduce the study comparison in either client. A simulation is optional.

```sh
millrace compare docs/language/examples/rebalancing.mr target/revised.mr LotSizeEffect
python -B clients/python/studio.py --host millrace --source docs/language/examples/rebalancing.mr --compare target/revised.mr --study LotSizeEffect
```

To inspect the original order from the terminal, request replay through
the Python client with the same manifest, tick and record index.

```sh
python -B clients/python/millrace.py docs/language/examples/rebalancing.mr --host millrace --manifest examples/markets/fund.json --through 12 --explain 8
```

The [host guide](../docs/design/host.md) covers the Python and Rust clients,
`millrace host`, `millrace compare`, participant permissions, persistent
recovery, retry IDs, run release and the editor protocol. The
[host measurements](../docs/benchmarks/m10-followup.md) cover observation,
participant lookup and explanation latency.

### Compare execution paths

```sh
cargo run --locked --release -p millrace --example scaling
cargo run --locked --release -p millrace --example distributed
```

The first example compares the fund decisions across the portable VM,
linked Rust kernels, optimised plans and parallel workers. The second
starts separate worker processes, checkpoints two stochastic replicas
and checks their settlement against serial execution. See the
[execution guide](../docs/design/scaling.md) for shared memory limits,
uneven workloads, resident workers and durable publication. The
[release measurements](../docs/benchmarks/m9.md) and [follow-up results](../docs/benchmarks/m9-followup.md)
compare throughput, memory use and transfer size.

## Run the integrated economies

```sh
millrace simulate examples/dynamics/sectors.mr --for 3650d --trade-archive target/sector-trades --save target/sectors.mrc --tables series,institutional_events,payments,trade_events -o target/sectors
millrace simulate examples/markets/session.mr --through 57601000000 --trade-archive target/session-trades --save target/session.mrc --tables series,trade_events,institutional_events -o target/session
```

[Production](dynamics/sectors.mr) uses seconds. Try `--for 1d`
for one day. The [market](markets/session.mr) uses microseconds, opens
at 09:00 and allows a second for deliveries after the 16:00 close.
Read `series.parquet` in each output directory. Stocks are closing
values. Sum flows such as output and volume over complete periods.

To run a policy arm, copy [sectors.json](dynamics/sectors.json),
change `economy.services.desks.line.ceiling` to 100 or
`economy.services.books.equities.settlement_delay` to 10800, label
`economy.metrics.arm` and supply the copy with `--manifest`.
Use fresh archive, checkpoint and dataset paths. The
[paired study](../docs/benchmarks/sustained.md) runs all six arms.

### Compare policies on the same shocks

```sh
millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json
millrace compare examples/dynamics/sectors.mr --against examples/dynamics/slow.json --for 1w --replicates 8 -o week
```

The first command tightens credit for one day. The second changes settlement
delay for one week and saves paired estimates and policy inputs as Parquet.
See [comparison conventions](../docs/design/cli.md#paired-simulation).

### Evaluate a household substitution

```sh
millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json --substitute family.consumer=FixedBasket --tolerance 'output=5%,18.25' --first-replicate 16 --replicates 16 --for 365d
```

This replays the [annual evaluation](../docs/benchmarks/sustained.md) on
replicates 16–31. Replace `tight.json` with `slow.json` for the other policy.
Read the baseline and policy-response errors separately. A short illustrative
run can pass both limits even when the annual evaluation fails.
