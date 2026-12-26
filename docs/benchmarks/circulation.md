# Sustained simulation controls

[Architecture review](../reviews/sustained.md) · [Probe](circulation.py) ·
[Mechanism](../../examples/dynamics/circulation.mr) · [Job](../../examples/dynamics/circulation.json)

From the repository root, build the release CLI and run the checks with
Python 3.10 or later. No Python packages are needed.

```sh
cargo build --locked --release -p millrace-cli
python -B docs/benchmarks/circulation.py
```

The original measurements below predate [external settlement storage](trade-archive.md).
The probe now also compares archived history and replay.

## One initial delivery, two balance sheets

One tick is a second. A firm starts with 1,000 öre and a household with
zero. A wage at the start of the day and spending twelve hours later
each schedule the other's next turn. Every turn requests the regular
amount if affordable and the reduced amount of 100 otherwise. The
participants read their own posted cash. The clock continues even after
a refusal. State counts attempts, including unsuccessful ones.

| Day | Wage | Household cash before spending | Spending | Firm at close | Household at close |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 300 | 300 | 100 | 800 | 200 |
| 2 | 300 | 500 | 400 | 900 | 100 |
| 3 | 300 | 400 | 400 | 1,000 | 0 |

Day 3 tests equality at the threshold. Cash returns to its initial
distribution and the three-day payment pattern repeats. The counters
continue increasing. For D whole days use `--through` equal to
`86400 * D - 1`. The next wage is pending. The manifest's grants expire
at tick 4,000,000,000 and its work limit is finite.

Change only the household's regular amount to 1,000. The first different
payment is spending on day 2 at tick 129,600. After four days of spending
100, the firm has 200. Its wage falls from 300 to 100 on day 5 at tick
345,600. The household then has 900, spends 100 and returns to 800.
That daily pattern persists. Both arms conserve the same cash. The
different flow of payments is an implication of the rules, with no
empirical claim about wages or consumption.

The probe checks the time, parties, amount and acceptance of all 7,300
payments per arm over 3,650 days against these two hand-derived patterns.
Closing balances are [900, 100] and [200, 800]. The full baseline has
29,200 records. Each arm resumes from just after the day 1,825 wage with
the next spending turn pending and reproduces the uninterrupted JSON
byte for byte at the same horizon. A separate refusal control changes
only reduced spending to 400. Day 1 ends at [700, 300] with both attempts
counted and one turn pending.

## Retention and replay

The baseline runs in three modes. Full is the default. Trace and compact
use `Required` with an empty archive, with tracing on and off respectively.
All three reproduce their own uninterrupted JSON after restart. At ten
years the trace mode also reproduces every full record. Compact matches
the full summary apart from the retained count. It cannot answer path
questions from that summary alone.

| Days | Full image, bytes | Trace image, bytes | Compact image, bytes |
| ---: | ---: | ---: | ---: |
| 365 | 59,625 | 32,643 | 191 |
| 3,650 | 602,745 | 332,673 | 191 |
| 36,500 | 6,242,587 | 3,541,615 | 199 |

Only one future turn and two counters are needed in this example in
addition to the accounts and run metadata. A compact checkpoint can grow
slightly as encoded integers widen. Serialized bytes exclude the supplied
plan, VM scratch, allocation capacity and process overhead.

## A market with the same two reusable tickets

The probe derives a second job from [fund.json](../../examples/markets/fund.json).
It removes the strategy bindings, retains just the two initial order
events and repeats both orders every ten ticks. This isolates venue
storage with fixed inputs. Each ask at tick 10i + 1 crosses the next bid
at 10i + 2 for one share at 2,400. Cash settles at 10i + 7 with fee 5.
At tick 10n both future orders are pending and all n trades have settled.
The script checks every fill and settlement time and the exact balances.

| Settled trades | Pending | Trace records | Compact image, bytes | JSON bytes |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 2 | 0 | 270 | 2,908 |
| 100 | 2 | 0 | 2,720 | 21,509 |
| 10,000 | 2 | 0 | 300,324 | 1,939,422 |

The [market commit](../../crates/millrace-markets/src/trial.rs) retains
settled trades and venue indices even with tracing disabled. The
[CLI summary](../../crates/millrace-cli/src/simulation/machine.rs) includes
the trades. This is the current evidence contract. Cutting the report to
a page would leave the underlying storage unchanged.

## Measurement conditions

Engine revision `8e933e4`, Rust 1.100.1, x86_64-pc-windows-msvc, Intel
Core Ultra 9 275HX, 24 logical processors, one serial simulation per CLI
process on a shared machine. No affinity. The cash control has no draws.
For each cell one untimed process creates the final image. Five further
fresh processes run with `-q` and captured stdout, without saving.

| Days | Full ms, median (range) | Trace ms, median (range) | Compact ms, median (range) |
| ---: | ---: | ---: | ---: |
| 365 | 17.20 (16.53–18.26) | 18.35 (17.68–18.75) | 17.88 (15.47–19.54) |
| 3,650 | 29.96 (28.69–30.72) | 26.26 (25.40–27.27) | 30.83 (28.83–31.16) |
| 36,500 | 160.04 (149.67–163.09) | 144.70 (137.26–148.54) | 125.65 (123.11–139.34) |

Timings vary across sessions. A second invocation on the same machine
gave 36,500-day medians of 227.41, 187.11 and 189.76 ms respectively.
The checkpoint lengths and economic checks were unchanged.

These are end-to-end observations including process launch, loading,
compilation, execution and reporting. They give no separate kernel,
allocation, peak RSS, teardown or tail-latency measurement. Retention
modes have different evidence duties. The matrix varies elapsed days
at fixed activity per day. It gives no population scaling result.
