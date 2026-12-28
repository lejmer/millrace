"""Create independent pricing controls and scale the North replay fixture."""

import argparse
import csv
import hashlib
import json
import math
import shutil
import tempfile
from collections.abc import Iterator
from decimal import Decimal
from pathlib import Path
from random import Random
from typing import Final

import duckdb

PROJECT: Final = Path(__file__).resolve().parents[2] / "north"
DAY: Final = 86_400
DECISION: Final = 12 * DAY
YEAR: Final = 365 * DAY
SPOT: Final = 104.50
RATE: Final = 0.03
DIVIDEND: Final = 0.01
BASE: Final = 0.18
HIGH: Final = 0.52
EVENT: Final = 73 / 365
PROBABILITY: Final = 0.25
STRIKES: Final = (8360, 9405, 10450, 11495, 12540)
KEYS: Final = {
    "timestamp": "BIGINT",
    "published": "BIGINT",
    "sequence": "BIGINT",
    "version": "BIGINT",
}
CLOSE_SCHEMA: Final = {
    **KEYS,
    "last": "DECIMAL(18,2)",
}
MARK_SCHEMA: Final = {
    **KEYS,
    "shares": "BIGINT",
    "raw": "DECIMAL(18,2)",
    "cash": "DECIMAL(18,2)",
    "wealth": "DECIMAL(18,2)",
    "strike": "DECIMAL(18,2)",
}
RATE_SCHEMA: Final = {
    **KEYS,
    "start_tick": "BIGINT",
    "end_tick": "BIGINT",
    "basis_points": "BIGINT",
}
CHAIN_SCHEMA: Final = {
    **KEYS,
    "strike": "DECIMAL(18,2)",
    "is_call": "BOOLEAN",
    "expiry": "BIGINT",
    "bid": "DECIMAL(18,2)",
    "ask": "DECIMAL(18,2)",
}


class Options(argparse.Namespace):
    destination: Path
    extra_quotes: int
    extra_strikes: int
    seed: int


def normal(x: float) -> float:
    return math.erfc(-x / math.sqrt(2.0)) / 2.0


def call_price(strike: float, years: float, variance: float) -> float:
    forward = SPOT * math.exp((RATE - DIVIDEND) * years)
    width = math.sqrt(variance)
    d1 = math.log(forward / strike) / width + width / 2.0
    d2 = d1 - width

    return math.exp(-RATE * years) * (forward * normal(d1) - strike * normal(d2))


def midpoint(cents: int, years: float) -> int:
    strike = cents / 100
    low = BASE**2 * years
    switched = BASE**2 * min(EVENT, years) + HIGH**2 * max(years - EVENT, 0)
    regular = call_price(strike, years, low)
    alternative = call_price(strike, years, switched)

    return round(100 * ((1 - PROBABILITY) * regular + PROBABILITY * alternative))


def contracts(extra: int) -> Iterator[tuple[int, int]]:
    for term in (YEAR // 2, YEAR):
        for strike in STRIKES:
            yield term, strike

    # Extend the grid after the original ten to preserve withheld identities.
    for index in range(extra):
        strike = 8500 + index * 4000 // extra

        if strike in STRIKES:
            continue

        for term in (YEAR // 2, YEAR):
            yield term, strike


def price(cents: int) -> str:
    return f"{cents // 100}.{cents % 100:02d}"


def chain(path: Path, extra: int) -> None:
    with path.open("x", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(CHAIN_SCHEMA)

        for sequence, (term, strike) in enumerate(contracts(extra), 1):
            mid = midpoint(strike, term / YEAR)
            writer.writerow(
                (
                    DECISION,
                    DECISION,
                    sequence,
                    0,
                    price(strike),
                    "true",
                    DECISION + term,
                    price(mid - 5),
                    price(mid + 5),
                ),
            )


def history(path: Path, extra: int, seed: int) -> None:
    rng = Random(seed)
    sequence = 100
    source = PROJECT / "data" / "closes.csv"

    with (
        source.open(encoding="utf-8", newline="") as original,
        path.open("x", encoding="utf-8", newline="") as stream,
    ):
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(CLOSE_SCHEMA)

        for row in csv.DictReader(original):
            writer.writerow(row.values())
            tick = int(row["timestamp"])

            if not extra or tick >= 11 * DAY or int(row["version"]):
                continue

            # Generate strictly after a visible close. No future close or
            # revision is used to form the conditional path.
            value = float(row["last"])
            previous = 0

            for index in range(1, extra + 1):
                offset = index * DAY // (extra + 1)
                dt = (offset - previous) / YEAR
                shock = rng.gauss(0.0, math.sqrt(dt))
                value *= math.exp((0.05 - BASE**2 / 2) * dt + BASE * shock)
                previous = offset
                sequence += 1
                event = tick + offset

                writer.writerow(
                    (
                        event,
                        event + 1,
                        sequence,
                        0,
                        price(round(value * 100)),
                    ),
                )


def transcode(source: Path, target: Path, schema: dict[str, str]) -> None:
    with duckdb.connect() as database:
        database.execute("SET threads=1")
        database.execute("SET memory_limit='128MB'")
        database.read_csv(
            str(source),
            columns=schema,
            header=True,
        ).write_parquet(
            str(target),
            compression="snappy",
            row_group_size=8192,
        )


def marks(data: Path) -> None:
    with (
        (data / "closes.csv").open(encoding="utf-8", newline="") as source,
        (data / "marks.csv").open("x", encoding="utf-8", newline="") as target,
    ):
        writer = csv.writer(target, lineterminator="\n")
        writer.writerow(MARK_SCHEMA)

        for row in csv.DictReader(source):
            tick = int(row["timestamp"])

            if tick >= DECISION:
                continue

            shares = 1 if tick < 7 * DAY else 2
            raw = Decimal(row["last"]) * (2 // shares)
            cash = Decimal("1.00") if tick >= 9 * DAY else Decimal("0.00")
            strike = Decimal("200.00") / shares

            writer.writerow(
                (
                    *(row[key] for key in KEYS),
                    shares,
                    raw,
                    cash,
                    shares * raw + cash,
                    strike,
                ),
            )


def fingerprint(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def generate(options: Options) -> None:
    destination = options.destination.resolve()

    if destination.exists():
        raise FileExistsError(destination)

    destination.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        staging = Path(temp) / "project"
        data = staging / "data"
        data.mkdir(parents=True)

        for module in PROJECT.glob("*.mr"):
            shutil.copyfile(module, staging / module.name)

        entry = (PROJECT / "north.mr").read_text(encoding="utf-8")
        columnar = entry.replace("Csv(", "Parquet(").replace(".csv", ".parquet")
        (staging / "columnar.mr").write_text(
            columnar.replace("module north;", "module columnar;"),
            encoding="utf-8",
        )

        actions = (PROJECT / "actions.mr").read_text(encoding="utf-8")
        binary = actions.replace("Csv(", "Parquet(").replace(".csv", ".parquet")
        (staging / "positions.mr").write_text(
            binary.replace("module actions;", "module positions;"),
            encoding="utf-8",
        )

        history(data / "closes.csv", options.extra_quotes, options.seed)
        marks(data)
        chain(data / "chain.csv", options.extra_strikes)

        shutil.copyfile(PROJECT / "data" / "forwards.csv", data / "forwards.csv")

        for name, schema in (
            ("closes", CLOSE_SCHEMA),
            ("marks", MARK_SCHEMA),
            ("chain", CHAIN_SCHEMA),
            ("forwards", RATE_SCHEMA),
        ):
            transcode(
                data / f"{name}.csv",
                data / f"{name}.parquet",
                schema,
            )

        manifest = {
            "seed": options.seed,
            "extra_quotes": options.extra_quotes,
            "extra_strikes": options.extra_strikes,
            "duckdb": duckdb.__version__,
            "sha256": {file.name: fingerprint(file) for file in sorted(data.iterdir())},
        }
        (data / "generation.json").write_text(
            json.dumps(manifest, indent=4) + "\n",
            encoding="utf-8",
        )

        staging.rename(destination)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--extra-quotes", type=int, default=0)
    parser.add_argument("--extra-strikes", type=int, default=0)
    parser.add_argument("--seed", type=int, default=271828)
    options = parser.parse_args(namespace=Options())

    if not 0 <= options.extra_quotes < DAY:
        parser.error("--extra-quotes must be between 0 and 86399")

    if not 0 <= options.extra_strikes <= 4000:
        parser.error("--extra-strikes must be between 0 and 4000")

    generate(options)


if __name__ == "__main__":
    main()
