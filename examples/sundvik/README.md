# Sundvik · A year in a town of 10,000

A foreign customer sometimes pays North Foods a week late. North owes
SEK 90 million in wages four days after the invoice is due. Should Coast
Bank offer a larger payroll facility? Would that protect shop receipts
enough to reduce the cooperative's need for credit at a different bank?

Sundvik is a fictional open economy. All prices, contracts, endowments
and behavioural rules are synthetic. The simulation tests a mechanism
and its consequences under stated assumptions.

## Run it

Build once from the repository root. The CLI follows local imports.
Check the economy on its own, run the annual experiment, then compare
two policies on the same random draws.

```sh
cargo build --release --locked -p millrace-cli
target/release/millrace check examples/sundvik/sundvik.mr
target/release/millrace simulate examples/sundvik/experiments.mr
target/release/millrace compare examples/sundvik/experiments.mr PayrollBridge
```

Add `-o target/sundvik-year` to export the default Parquet tables.
Select the alternative alone with `--experiment PayrollBridge`. For a
shorter run, January ends at tick `2678399999999`. Choose a fresh
destination for each dataset.

```sh
target/release/millrace simulate examples/sundvik/experiments.mr --experiment PayrollBridge --through 2678399999999 -o target/january
target/release/millrace compare examples/sundvik/experiments.mr PayrollBridge --replicates 8 --first-replicate 10
```

Use `--seed` and `--replicate` to select another year of shocks. To
inspect the compiled calendar and contracts, add
`--emit-job target/annual.json` to a simulation. This optional file
can be replayed against the same sources with `--manifest` and the
original inclusive `--through` tick.

## How to read the project

Start at [sundvik.mr](sundvik.mr). It exports `scenario Sundvik`, the
population, institutions and links. Checking it loads 17 modules and no
studies. The dependencies point in one direction. You can import the
town into a new study without importing any existing experiment.

- [experiments.mr](experiments.mr) imports the town. `Annual` supplies
  calendar, permissions, service agreements, schedules and observations.
  `PayrollBridge` and `RentBuffer` inherit those choices and each change one.
- [hypotheses.mr](hypotheses.mr) imports just the decision models it tests.
  It can check a lending rule without instantiating a bank or a town.
- [watch.mr](watch.mr) is the independent treasury forecast used by the
  Python research example. It sees only the observed cash and facility.

```millrace
expt PayrollBridge
{
    using Annual;

    intervene northLine.ceiling = 65_000_000;
}
```

The currency is SEK with two decimal places. Write the amount in kronor.
The compiler handles the conversion to öre and rejects a fractional öre.
See [source deployments](../../docs/language/deployments.md) for all terms.

## Inside each sector

[contracts.mr](contracts.mr) defines shared units and event payloads.
A model answers a question about the current inputs. A mechanism chooses
when to ask, draws random values, maintains state and proposes effects.
Actors own accounts and install mechanisms in roles.

| Sector and actors | Where the decisions live |
| --- | --- |
| [Households](households/household.mr) | [Savings](households/savings.mr) determines rent coverage and spendable cash. [Consumption](households/consumption.mr) determines basket preference, spending and unmet demand. |
| [Businesses](businesses/firm.mr) | [Employment](businesses/employment.mr) tests whole-payroll coverage. [Production](businesses/production.mr) calls for a full lot below the stock threshold. [Pricing](businesses/pricing.mr) divides the cooperative's SEK 42m bid budget by 10,000 subscriptions. |
| [Banks](banking/bank.mr) | [Lending](banking/lending.mr) combines the [liquidity gap](banking/liquidity.mr) with [draw eligibility](banking/creditworthiness.mr). A borrower with outstanding principal cannot request another advance. The bank service checks the ceiling and available funds. |
| [Markets](markets/exchange.mr) | [Valuation](markets/valuation.mr) marks portfolios. [Activity](markets/activity.mr) sets the session profile, arrival intensity and probabilities. [Execution](markets/execution.mr) sizes orders, checks resources and sets quote and order limits. |

Try the isolated rules before changing an experiment. These hypotheses
search the stated finite domains for counterexamples.

```sh
target/release/millrace study examples/sundvik/hypotheses.mr NoOverproduction
target/release/millrace study examples/sundvik/hypotheses.mr NoSecondDraw
target/release/millrace study examples/sundvik/hypotheses.mr PositiveSpread
```

## From one basket to a town

Start with a household that has SEK 15,000, owes no back rent and
wants the extra items. The CLI accepts inputs in storage units, so
1,500,000 öre represents SEK 15,000. Run both models in isolation.

```sh
target/release/millrace run examples/sundvik/households/consumption.mr Consumption cash=1500000 overdue=false extra=true
target/release/millrace run examples/sundvik/households/consumption.mr PrecautionaryConsumption cash=1500000 overdue=false extra=true
target/release/millrace study examples/sundvik/hypotheses.mr RentComesFirst
```

The usual basket costs SEK 11,500. Reserving SEK 8,000 leaves SEK 7,000 to
spend, a shortfall of SEK 4,500. The hypothesis checks six combinations
at or below the reserve. It makes no claim about balances outside that set.

Now follow `Budget.checkout` in [household.mr](households/household.mr). The handler
draws the basket preference, supplies it to a local model and proposes
the payment. The model calculates the amounts. It has no account handle.
In [exchange.mr](markets/exchange.mr), the investor instead keeps a persistent
`TradingActivity` instance. Its outputs depend on the current session,
holdings, observed stress and available cash.

Finally, replace only the operators' checkout rule. The other five
populations keep the original behaviour. The loan ceiling stays fixed.

```millrace
expt RentBuffer
{
    using Annual;

    substitute operators.home.consumption = PrecautionaryConsumption;
}
```

```sh
target/release/millrace compare examples/sundvik/experiments.mr RentBuffer
```

Inspect `cut_operators` and `amount_retail` together. In the default
synthetic year, keeping a household reserve leads to more basket cuts
and more borrowing by the cooperative. The first metric counts household
checkout events, so the same person can appear in several months.
With `--replicates 8` (seed 17, replicates 0–7), operators cut their
baskets an average of 3,068 more times per year and the cooperative
borrowed about SEK 139 million more per year. The paired standard
errors were 244 checkouts and SEK 15.5 million. These figures describe
variation under this synthetic model. They do not measure forecast
accuracy for a real town.

## Read the graph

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

Creation draws depend on qualified actor names. The move to
`households.household` changes the initial sample for a given seed.
See the [replay checks](../../docs/benchmarks/sundvik.md#replaying-a-module-change)
when comparing runs across revisions.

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

## Audit the result and test a forecast

The [optional Python tools](../python/sundvik/README.md) reconstruct the
ledger from CSV, compare the policy across eight paired years and turn
daily observations into a research dataset for [watch.mr](watch.mr).
See the [measurements and counterexample](../../docs/benchmarks/sundvik.md)
for why a warning that catches late wages can fail to predict demand.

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
