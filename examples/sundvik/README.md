# Sundvik · A year in a town of 10,000

A foreign customer sometimes pays North Foods a week late. North owes
SEK 90 million in wages four days after the invoice is due. Should Coast
Bank offer a larger payroll facility? Would that protect shop receipts
enough to reduce the cooperative's need for credit at a different bank?

Sundvik is a fictional open economy. All prices, contracts, endowments
and behavioural rules are synthetic. The simulation tests a mechanism
and its consequences under stated assumptions.

## Run it

From the repository root with Python 3.12+ and the repository's Rust toolchain.
The launcher uses only the Python standard library. The default run builds
the release CLI and exports a full year in Parquet.

```sh
python -B examples/sundvik/run.py
```

Open `target/sundvik/job.json` for the exact calendar, terms and seed.
The dataset in `target/sundvik/baseline` includes the manifest, payments,
trades, positions, loan decisions, balances and daily series. Each run uses
a new directory. Give a different name with `-o` for another run.

For a ledger audit and the paired policy study, run the following. Use
`--compare 1` for a quicker first look. `--millrace PATH` selects a
prebuilt binary. The single exported path uses replicate 0 by default.
The comparison uses fresh paired paths starting at 10 and saves their
aggregate evidence in `comparison.json`.

```sh
python -B examples/sundvik/run.py --csv --compare 8 -o target/sundvik-policy
```

To export and audit the same individual year under the enlarged credit
line, use the following command. The alternative tables are in `bridge`.

```sh
python -B examples/sundvik/run.py --csv --bridge -o target/sundvik-bridge
```

[Audit](audit.py) reconstructs each closing account from opening cash,
payments, hires, purchases, credit activity and settled equity consideration.
It checks each household received the right income from its employer and
paid rent exactly once per month, the two loan books closed, share title
reconciles by position, and traded volume and print counts match the tape.
A missed first due date counts as late even if the retry succeeds.

To work directly with the CLI, expand the calendar once. The last tick
below includes 31 December. Use `2678399999999` for January alone.

```sh
python -B examples/sundvik/schedule.py target/sundvik-job.json
target/release/millrace check examples/sundvik/sundvik.mr
target/release/millrace simulate examples/sundvik/sundvik.mr --manifest target/sundvik-job.json --through 31535999999999 --tables series,payments,trades,credit_desks,institutional_events -o target/sundvik-direct
target/release/millrace compare examples/sundvik/sundvik.mr --manifest target/sundvik-job.json --against examples/sundvik/bridge.json --through 31535999999999 --replicates 8 --first-replicate 10
```

## Read the graph

Start with `scenario Sundvik` at the bottom of [sundvik.mr](sundvik.mr).
Follow a single operator from payday through rent and checkout. Then
follow North's bank request upstream and the cooperative's next funding
review downstream. [Terms](terms.json) supply the legal accounts, assets,
service permissions, limits, trading rules and metrics. [Schedule](schedule.py)
expands dates into absolute ticks. Millrace executes the decisions, stochastic
draws, transfers, matching, settlement and interventions.

```mermaid
flowchart TD
    Foreign["Foreign sector"] -->|Export receipts| North["North Foods"]
    Coast["Coast Bank"] <-->|Payroll facility| North
    North <-->|Packing and wholesale lots| Coop["Cooperative"]
    Union["Union Bank"] <-->|Inventory facility| Coop
    Homes["Housing operator"] -->|Power payments| Foreign
    Homes -->|Catering| North
    North -->|Payroll| People["10,000 residents"]
    Coop -->|Payroll| People
    Homes -->|Payroll| People
    People -->|Rent| Homes
    People -->|Purchases| Coop
    North -->|Levy| Town["Municipality"]
    Coop -->|Levy| Town
    Homes -->|Levy| Town
    Town -->|Wages and pensions| People
    People <-->|Employee investors| Book["North equity book"]
    Dealer["Dealer"] <-->|Quotes and fills| Book
    Fund["Value fund"] <-->|Rebalancing| Book
    Foreign -.->|Payment news| Dealer
    Foreign -.->|Payment news| Fund
    Foreign -.->|Payment news| People
```

Each resident has one account and represents a one-adult household.
All six cohorts rent the same serviced housing package. Company levies
are separate from the net amounts below.

| Group | People | Payer | Monthly net SEK each |
| --- | ---: | --- | ---: |
| Operators | 3,000 | North Foods | 18,000 |
| Engineers | 1,000 | North Foods | 36,000 |
| Clerks | 2,000 | Cooperative | 20,000 |
| Caretakers | 1,000 | Housing operator | 28,000 |
| Nurses | 1,000 | Municipality | 26,000 |
| Retirees | 2,000 | Municipality | 16,000 |

Residents outside the employee share plan draw SEK 500–7,500 in opening
cash or, with probability 0.25, SEK 8,000–26,000. Engineers draw
SEK 1,500–14,000 or, with probability 0.45, SEK 18,000–95,000. Each
range is discrete uniform. Engineers also own 100 shares each. Wealth
and risk are separate draws. No household can spend another's balance.

### One month of contracts

| Date | What happens |
| --- | --- |
| 2–5 | Union Bank can fund the cooperative up to a SEK 92m cash target. North pays SEK 2m for a packing shift. The cooperative purchases 10,000 wholesale lots at SEK 4,200 each. Housing pays North SEK 4m for catering. |
| 8–12 | Housing pays SEK 32m for imported energy. North, the cooperative and housing remit fixed monthly levies of SEK 30m, 12m and 16m. |
| 19–21 | The foreign customer owes SEK 78m. Each invoice has a 40% independent chance of a seven-day delay. North asks for its exact payroll shortfall. Coast Bank either accepts the full request or refuses it. |
| 23–25 | Employers authorize whole payrolls. The municipality pays nurses and pensions. Rent of SEK 8,000 is due next. Households then choose an SEK 8,500 or 11,500 basket and spend at most their available cash. A household in arrears defers checkout. |
| 26–28 | Delayed wires arrive. Late payrolls run on the 27th and missed rent is retried on the 28th. A draw costs North SEK 120,000 or the cooperative SEK 60,000. Banks sweep available principal after fees. |

Contracts use calendar dates even on weekends. The cooperative
supplies the contracted packing shift and takes delivery of the lots.
The wholesale service retires the lots at delivery. Household subscription
payments represent retail revenue, with variable extras and possible
underpayment. They do not model per-item inventory or individual food intake.

### Equity market and time

The 2025 UTC calendar has 252 sessions from 09:00 to 16:30 on weekdays
excluding nine specified closures. A tick is **one microsecond**. The
engine advances to scheduled work and stochastic arrivals. It does not
iterate through each of the 31,536,000,000,000 possible instants.

Engineers submit immediate-or-cancel orders. Their private arrival rates
depend on wealth, sampled risk appetite and trading hour. Liquidity
needs and news affect the side. Wealth and risk affect size. A value
fund targets more shares when a wire is late. The dealer adjusts quotes
for inventory and news every 15 minutes. Its quote arrives after 35 µs,
fund orders after 160 µs and retail orders after 850 µs. A print is
published after 1 ms. Cash and title settle together after 15 minutes.
Orders, matches, prints and settlements are different observations.

The 210,000 outstanding shares belong initially to employees, the dealer
and the fund. The price anchors of SEK 100 and 96 are assumptions about
how the market interprets payment news. The book determines actual fills.
It is a small, prefunded market with one liquidity provider. It does
not estimate a real exchange's price formation or clearing rules.

## Generate a warning and try to disprove it

```sh
python -B examples/sundvik/research.py --years 8
```

[The research runner](research.py) runs a separate set of simulated
years, builds dated observations from their daily series and calls
`millrace research` on [the treasury model](watch.mr). Millrace searches
thresholds, emits `prediction.mr` in the `payroll` and `spending` folders
under `target/sundvik-research` and
checks the generated `AboveCut` and `BelowCut` hypotheses. Keep the
observations and generated source with the result.

The predictor is North's cash in whole SEK millions at close on the
20th, before its draw request. Test the same warning against two outcomes.
Does the factory miss payroll on the 23rd? Do more than half of the 3,000
operators cut their basket on the 25th? Each year contributes
12 related observations. The first year supplies the majority benchmark.
Replicates 1–8 form eight independent holdout blocks. The data use
consecutive day indices across years, with feature and label available
only on their own dates. Both horizons stay inside each month.

[Measured results and counterexample](../../docs/benchmarks/sundvik.md)
show why a verified liquidity rule can be a poor demand forecast.

## Inspect the data

With DuckDB installed, this query counts settled fills by hour of execution.
Use the CSV files with the Python standard library if preferred.

```python
from typing import Final

import duckdb

QUERY: Final = """
    SELECT (filled_tick // 3600000000) % 24 AS hour_utc,
           count(*) AS fills, sum(quantity) AS shares,
           sum(amount_minor) / (100.0 * sum(quantity)) AS vwap_sek
    FROM 'target/sundvik/baseline/trades.parquet'
    WHERE settled_tick IS NOT NULL
    GROUP BY hour_utc ORDER BY hour_utc
"""

print(duckdb.sql(QUERY))
```

Join accounts to actors by `actor_id`. Repeated paths such as
`operators.cash` identify a family. Use the actor name and member key
for the individual. Monetary integers in the tables are öre. Daily
balance and principal are closing stocks. Sum flows such as borrowing
or volume, never the closing balances.

## Check the Python example

The launchers and [benchmark](../../docs/benchmarks/sundvik.py) share
[simulation.py](simulation.py). Use the same [Ruff settings](../ruff.toml)
for both from the repository root. Ruff and mypy are development tools.
Running a simulation requires neither.

```sh
ruff format --check --config examples/ruff.toml examples/sundvik docs/benchmarks/sundvik.py
ruff check --config examples/ruff.toml examples/sundvik docs/benchmarks/sundvik.py
mypy --strict --python-version 3.12 --follow-imports=silent examples/sundvik docs/benchmarks/sundvik.py
```

Use `Optional[T]` for nullable values and `T | U` for other unions.
Keep constants annotated with `Final`. A trailing comma keeps each item
on its own line when Ruff formats a multiline call or collection.

## Limits of this economy

The model holds population, employment, contractual wages, rents,
production technology and public spending fixed. The foreign sector
has a funded account. Banks lend existing cash with a capped facility
and a flat fee. There is no deposit creation, monetary policy, interest
rate curve, bank capital regulation, bankruptcy process or housing resale.
An export delay is temporary and fully cures. Household saving buffers
are endogenous, but the model has no strategic default or migration.
Use the policy experiment to identify timing and exposure under these
contracts. A decision about a real credit limit would also need evidence
on losses, funding costs, other exposures and actual payment behaviour.
