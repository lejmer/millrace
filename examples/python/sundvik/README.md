# Auditing Sundvik from Python

Start with [the Millrace project](../../sundvik/README.md) to understand
the contracts and run the simulation directly. These optional tools use
Python 3.12+ and the repository's Rust toolchain. Run commands from the
repository root.

The launcher selects [experiments.mr](../../sundvik/experiments.mr) for
both simulation and policy comparison. It uses only the Python standard
library. The default run builds the release CLI and exports a full year in Parquet.

```sh
python -B examples/python/sundvik/run.py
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
python -B examples/python/sundvik/run.py --csv --compare 8 -o target/sundvik-policy
```

To export and audit the same individual year under the enlarged credit
line, use the following command. The alternative tables are in `bridge`.

```sh
python -B examples/python/sundvik/run.py --csv --bridge -o target/sundvik-bridge
```

[Audit](audit.py) reconstructs each closing account from opening cash,
payments, hires, purchases, credit activity and settled equity consideration.
It checks each household received the right income from its employer and
paid rent exactly once per month, the two loan books closed, share title
reconciles by position, and traded volume and print counts match the tape.
A missed first due date counts as late even if the retry succeeds.


## Generate a warning and try to disprove it

```sh
python -B examples/python/sundvik/research.py --years 8
```

[The research runner](research.py) runs a separate set of simulated
years, builds dated observations from their daily series and calls
`millrace research` on [the treasury model](../../sundvik/watch.mr). Millrace searches
thresholds, emits `prediction.mr` in the `payroll` and `spending` folders
under `target/sundvik-research` and
checks the generated `AboveCut` and `BelowCut` hypotheses. Keep the
procedure in `observations.json`, the ordered feature and label vintages
in `observations.csv` and the generated source with the result. Replay
the payroll job from the repository root with the same executable.

```sh
millrace research examples/sundvik/watch.mr --manifest target/sundvik-research/payroll/observations.json --observations target/sundvik-research/payroll/observations.csv
```

The predictor is North's cash in whole SEK millions at close on the
20th, before its draw request. Test the same warning against two outcomes.
Does the factory miss payroll on the 23rd? Do more than half of the 3,000
operators cut their basket on the 25th? Each year contributes
12 related observations. The first year supplies the majority benchmark.
Replicates 1–8 form eight independent holdout blocks. The data use
consecutive day indices across years, with feature and label available
only on their own dates. Both horizons stay inside each month.

[Measured results and counterexample](../../../docs/benchmarks/sundvik.md)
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

The launchers and [benchmark](../../../docs/benchmarks/sundvik.py) share
[simulation.py](simulation.py). Use the same [Ruff settings](../../ruff.toml)
for both from the repository root. Ruff and mypy are development tools.
Running a simulation requires neither.

```sh
ruff format --check --config examples/ruff.toml examples/python/sundvik docs/benchmarks/sundvik.py
ruff check --config examples/ruff.toml examples/python/sundvik docs/benchmarks/sundvik.py
mypy --strict --python-version 3.12 --follow-imports=silent examples/python/sundvik docs/benchmarks/sundvik.py
```

Use `Optional[T]` for nullable values and `T | U` for other unions.
Keep constants annotated with `Final`. A trailing comma keeps each item
on its own line when Ruff formats a multiline call or collection.
