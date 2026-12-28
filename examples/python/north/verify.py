"""Cross-check a generated North project through the installed CLI."""

import argparse
import csv
import json
import math
import subprocess
from collections.abc import Iterator
from pathlib import Path
from typing import Final

DECISION: Final = 12 * 86_400
type Json = str | int | float | bool | None | list[Json] | dict[str, Json]


class Options(argparse.Namespace):
    project: Path
    millrace: str


def increments(project: Path, cutoff: int) -> Iterator[tuple[int, float]]:
    latest: dict[tuple[int, int], tuple[int, float]] = {}

    with (project / "data" / "closes.csv").open(encoding="utf-8", newline="") as stream:
        for row in csv.DictReader(stream):
            event = int(row["timestamp"])

            if event >= DECISION or int(row["published"]) > cutoff:
                continue

            key = event, int(row["sequence"])
            version = int(row["version"])

            if key not in latest or version > latest[key][0]:
                latest[key] = version, float(row["last"])

    previous_tick = -1
    previous = 0.0

    for (tick, _), (_, value) in sorted(latest.items()):
        if previous_tick >= 0:
            yield tick - previous_tick, math.log(value / previous)

        previous_tick = tick
        previous = value


def run(options: Options, module: str, study: str, *args: str) -> dict[str, Json]:
    raw = subprocess.check_output(
        [
            options.millrace,
            "study",
            str(options.project / f"{module}.mr"),
            study,
            "--format",
            "json",
            *args,
        ],
    )
    result: dict[str, Json] = json.loads(raw)

    return result


def compare(options: Options, *args: str, adjusted: bool = False) -> dict[str, Json]:
    study = "Adjusted" if adjusted else "Valuation"
    plain = run(options, "actions" if adjusted else "north", study, *args)
    binary = run(options, "positions" if adjusted else "columnar", study, *args)

    if plain.pop("snapshot_sha256") == binary.pop("snapshot_sha256"):
        raise ValueError("CSV and Parquet should have distinct physical fingerprints")

    for result in (plain, binary):
        result.pop("sources")
        curve = result.get("forwards")

        if isinstance(curve, dict):
            curve.pop("snapshot_sha256")

    if plain != binary:
        raise ValueError(f"CSV and Parquet disagree for {args}")

    return plain


def verify(options: Options, cutoff: int) -> None:
    result = compare(
        options,
        "--estimate",
        "forecast.history.price",
        "--as-of",
        str(cutoff),
    )
    count = result["observations"]
    drift = result["log_drift_per_second"]
    volatility = result["volatility_per_sqrt_second"]

    if not isinstance(drift, float) or not isinstance(volatility, float):
        raise ValueError("missing estimates")

    steps = list(increments(options.project, cutoff))
    mean = math.fsum(change for _, change in steps) / sum(dt for dt, _ in steps)
    variance = math.fsum((change - mean * dt) ** 2 / dt for dt, change in steps) / len(steps)

    if count != len(steps) + 1 or not math.isclose(mean, drift, rel_tol=1e-9):
        raise ValueError(f"incorrect selection or drift at {cutoff}")

    if not math.isclose(math.sqrt(variance), volatility, rel_tol=1e-10):
        raise ValueError(f"incorrect volatility at {cutoff}")

    print(f"{count} observations known at {cutoff}, drift {mean}, variance {variance}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("--millrace", default="millrace")
    options = parser.parse_args(namespace=Options())

    verify(options, DECISION - 1)
    verify(options, DECISION + 1)

    for cutoff, closing in ((DECISION - 1, 210), (DECISION + 1, 203)):
        result = compare(
            options,
            "--estimate",
            "account.history.wealth",
            "--as-of",
            str(cutoff),
            adjusted=True,
        )
        drift = result["log_drift_per_second"]
        expected = math.log(closing / 200) / (11 * 86_400)

        if not isinstance(drift, float) or not math.isclose(drift, expected, rel_tol=1e-9):
            raise ValueError(f"incorrect action adjustment at {cutoff}")

    compare(options, "--estimate", "forecast.history.price", "--score", "future")
    compare(options, "--calibrate", "surface.chain", "--paths", "128")
    compare(
        options,
        "--calibrate",
        "surface.chain",
        "--rates",
        "curve.strip",
        "--rate-model",
        "rate_risk",
        "--paths",
        "128",
    )
    print("Both vintages, frozen scores and paired prices agree across encodings.")


if __name__ == "__main__":
    main()
