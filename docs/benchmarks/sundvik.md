# Sundvik · What a larger payroll facility changes

[Model, contract calendar and run instructions](../../examples/sundvik/README.md)

A buyer delays settlement by seven days. The employer can afford its
wages over the month, but can it pay on the 23rd? Test whether increasing
Coast Bank's committed line from SEK 30m to SEK 65m prevents late wages,
then measure the effect on another bank's customer, the retail cooperative.

## Reproduce the calculations

Use fresh output directories from the repository root. The first two
commands export and independently reconcile the same synthetic year on
both terms. The first also runs a separate paired study. The third
generates and tests two forecasts. The last measures the release CLI.

```sh
python -B examples/python/sundvik/run.py --csv --compare 8 -o target/sundvik-policy
python -B examples/python/sundvik/run.py --csv --bridge -o target/sundvik-bridge
python -B examples/python/sundvik/research.py --years 8
python -B docs/benchmarks/sundvik.py
```

All runs use the 2025 calendar, seed 17 and group 0. A replicate starts
a fresh town. Consecutive years here do not roll forward the balance sheet.

## Check the mechanism by hand

Before its first export receipt, North has SEK 12m of opening cash, pays
2m for packing, collects 42m wholesale and 4m catering and pays 30m in
levies. That leaves 26m. If the 78m export wire is late, the largest
possible first draw is 90m − 26m = 64m. The bank rejects an oversized
request in full. An on-time payment leaves 104m before payroll.

Each completed month adds 2m before the 120,000 draw fee. Even with
eleven prior on-time payments, a December delay leaves a 42m gap. Thus
the small line always fails on a delay in this year. The large one
always covers the gap with at least 1m to spare. This is a deliberately
testable implication of the terms. The simulation adds information about
who then cuts spending, for how long and how much credit is needed elsewhere.

## One audited path

On replicate 0 the delayed payrolls were in February, March and June.
All arrears cleared by the monthly retry. A late rent event is a missed
first due date. A basket cut is a household spending less than its own
drawn target, including a skipped checkout.

| Measure | SEK 30m | SEK 65m |
| --- | ---: | ---: |
| Late payrolls | 3 | 0 |
| Late operator rent events | 2,071 | 0 |
| Household spending at the cooperative, SEK | 1,159,702,246.92 | 1,178,620,981.00 |
| Settled equity trades | 23,067 | 23,160 |
| Shares traded | 218,484 | 220,118 |

The baseline recorded 358,009 payment rows. Both ledgers reconciled
10,010 cash accounts, every custody position, 120,000 wholesale lots,
monthly income and rent per person, settlement amounts and timestamps,
publication counts and zero closing loan principal. No deliveries were
pending. The baseline had 47 seconds with multiple fills. The smallest
positive gap between fills was 1,554 µs. A one-second time grid would
lose the ordering information in those timestamps.

## Compare matched shocks

Annual means for eight paired replicates 10–17. The last column is
the sample standard deviation of within-pair differences divided by
the square root of eight. Each pair uses the same exogenous draw
identities. Trading and other state-dependent activity can diverge.
Amounts in millions are rounded after aggregation.

| Annual measure | Base | Bridge | Bridge − base | Paired SE |
| --- | ---: | ---: | ---: | ---: |
| Late customer payments | 4.875 | 4.875 | 0 | 0 |
| Late factory payrolls | 4.875 | 0 | −4.875 | 0.67 |
| Late operator rents | 1,952.75 | 0 | −1,952.75 | 166.20 |
| Operator basket cuts | 5,903.625 | 258.125 | −5,645.50 | 237.46 |
| Engineer basket cuts | 205 | 0 | −205 | 96.77 |
| North gross draws, SEK m | 0 | 260.82 | +260.82 | 37.00 |
| Co-op gross draws, SEK m | 127.13 | 31.37 | −95.76 | 22.96 |
| Co-op closing cash, SEK m | 120.33 | 150.13 | +29.80 | 2.22 |
| Equity volume, shares | 227,901.75 | 228,078 | +176.25 | 318.48 |

**Decision in this model.** If the goal is on-time payroll, arrange
the facility before the 21st. The shop can then plan for less frequent
borrowing, but it still draws on Union Bank. Gross draws count reuse of
the same line. Both lines finish at zero in every pair. Coast Bank earns
an extra SEK 585,000 in mean annual fees and Union Bank earns 262,500
less. No retail credit or procurement request failed. The evidence gives
little reason to infer an equity volume response.

The 65m facility is one feasible intervention. The comparison cannot
identify an optimal loan price, expected borrower loss or a welfare
maximum. Changing the payroll date, allowing partial draws or introducing
a permanent export default would change the question.

## One signal, two outcomes

Millrace searched 322 candidates over 161 whole-million balances from
0 to 160. It recovered `liquid < 60`. Both sides of the generated
threshold were entailed over their domains (60 below, 101 at or above).
This verifies the coverage calculation. Its predictive value depends
on the outcome chosen.

Replicate 0 sets the majority comparator. Replicates 1–8 provide 96
months in eight independent annual blocks with no excluded observations.
Each forecast uses information as of the 20th. The two checks reuse
the same simulated paths and are exploratory.

| Forecast | Correct | Training majority correct |
| --- | ---: | ---: |
| Payroll late on the 23rd | 96 / 96 | 57 / 96 |
| Over half of operators cut spending on the 25th | 70 / 96 | 83 / 96 |

Use the warning to trigger a treasury review. **Reject it as a standalone
demand forecast.** On 20 March of replicate 1 (decision 443) North had
30m. Payroll was late, yet only 587 of 3,000 operators cut spending.
The employer's coverage calculation omits the household buffers that
matter for the second outcome. At the 5% level Millrace reported
insufficient evidence of improvement for both tests after accounting for
the candidate search and eight blocks. The mechanical payroll result
does not establish performance on external data.

## Cost and replay

[Measurement script](sundvik.py) on Windows x64, Intel family 6 model
198, 24 logical CPUs, Rust 1.100.1 MSVC release, Python 3.14. One fresh
CLI process and destination per run, same source selection and 10,000 residents.
Discard one warmup per horizon. Times cover launch, Millrace compilation,
execution and Parquet writing. They exclude Cargo,
hashing and the separate Python audit.

| Horizon | Three wall times (s) | Median (s) | Max observed working set (MiB) | Accepted steps | Parquet bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| January | 0.365, 0.337, 0.363 | 0.363 | 34.03 | 7,282 | 1,329,717 |
| Full year | 2.730, 2.760, 2.681 | 2.730 | 43.22 | 108,343 | 3,040,617 |

The script polls Windows peak working set every 25 ms. Other platforms
report time and output only. This measures the whole process and does
not isolate compiler allocations, engine memory or disk cache. All
21 Parquet tables matched their warmup SHA-256 at each horizon. For
each arm we also compared all 21 annual CSV tables with the previous
job-driven example. Only the module qualifier on events and units and
the experiment names changed. Run metadata is outside these comparisons.
These measurements vary horizon at fixed population and do not establish
a speedup.
