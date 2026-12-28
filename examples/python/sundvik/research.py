"""Generate and score a liquidity warning against fresh Sundvik years."""

import argparse
import csv
import json
import subprocess
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from datetime import date
from pathlib import Path
from typing import Final, Optional

from audit import Panel, series
from simulation import DAYS, EXPERIMENTS, ROOT, START, executable, simulate

MINOR_PER_MILLION: Final = 100_000_000
DECISION_DAYS: Final = tuple((date(START.year, month, 20) - START).days for month in range(1, 13))

type JsonValue = str | int | float | Sequence[JsonValue] | Mapping[str, JsonValue]
type Document = dict[str, JsonValue]


@dataclass(frozen=True)
class Outcome:
    description: str
    horizon: int
    metric: str
    threshold: int


# The two warnings share the same signal. Their labels arrive on different days.
OUTCOMES: Final = {
    "payroll": Outcome(
        description="North misses payroll on the 23rd",
        horizon=3,
        metric="traffic_late_operators",
        threshold=0,
    ),
    "spending": Outcome(
        description="More than 1500 operator households cut their basket on the 25th",
        horizon=5,
        metric="cut_operators",
        threshold=1_500,
    ),
}


class Options(argparse.Namespace):
    millrace: Optional[Path]
    output: Path
    years: int


def ceiling_millions(manifest: Path) -> int:
    job = json.loads(manifest.read_text(encoding="utf-8"))
    limit: int = job["economy"]["services"]["desks"]["northLine"]["ceiling"]
    line, remainder = divmod(limit, MINOR_PER_MILLION)

    if remainder:
        raise ValueError("Facility must be integral SEK millions for this proxy")

    return line


def facility_limits(cli: Path, directory: Path) -> tuple[int, int]:
    # Resolve the alternative at tick zero without simulating another year.
    bridge = directory / "bridge.json"
    command: list[str | Path] = [
        cli,
        "simulate",
        EXPERIMENTS,
        "--experiment",
        "PayrollBridge",
        "--through",
        "0",
        "--emit-job",
        bridge,
        "--quiet",
    ]

    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)

    return ceiling_millions(directory / "year-0/job.json"), ceiling_millions(bridge)


def facility_rule(as_of: int, limits: tuple[int, int]) -> Document:
    baseline, bridge = limits

    return {
        "id": "coast.facility",
        "revision": 1,
        "target": "facility",
        "category": "institutional",
        "statement": "Maximum draw in whole SEK millions",
        "unit": "int",
        "rationale": "The lender rejects an oversized request in full.",
        "origin": "Sundvik Coast Bank",
        "value": {"Integer": baseline},
        "start": 0,
        "end": as_of + 1,
        "available": 0,
        "alternatives": [baseline, bridge],
        "evidence": ["experiments.mr Annual northLine", "experiments.mr PayrollBridge"],
    }


@dataclass(frozen=True)
class Study:
    manifest: Document
    features: Sequence[tuple[int, int]]
    labels: Sequence[tuple[int, int]]

    def write_series(self, path: Path) -> None:
        with path.open("x", encoding="utf-8", newline="") as file:
            writer = csv.writer(file)
            writer.writerow(("role", "event", "available", "revision", "value"))

            for role, observations in (("feature", self.features), ("label", self.labels)):
                for day, value in observations:
                    writer.writerow((role, day, day, 1, value))


def study(
    panels: Sequence[Panel],
    outcome: Outcome,
    limits: tuple[int, int],
) -> Study:
    proxy: Document = {
        "predictor": "North cash on the 20th, whole SEK millions",
        "outcome": outcome.description,
        "population": "Sundvik baseline months",
        "horizon": outcome.horizon,
    }

    decisions: list[int] = []
    features: list[tuple[int, int]] = []
    labels: list[tuple[int, int]] = []
    blocks: list[int] = []

    for index, panel in enumerate(panels):
        # The first year supplies the majority benchmark. Each later year is one block.
        offset = DAYS * index

        if index > 0:
            blocks.append(offset + DECISION_DAYS[0])

        for day in DECISION_DAYS:
            decision = offset + day
            cash = panel["balance_north"][day] // MINOR_PER_MILLION
            observed = panel[outcome.metric][day + outcome.horizon]

            decisions.append(decision)
            features.append((decision, cash))
            label = int(observed > outcome.threshold)
            labels.append((decision + outcome.horizon, label))

    as_of = DAYS * len(panels)
    dataset: Document = {
        **proxy,
        "adapter": 1,
        "independent_holdout": False,
        "unit": "int",
        "vintage": "sundvik-2025",
        "split": DAYS,
        "as_of": as_of,
        "missing": "Reject",
        "decisions": decisions,
        "features": [],
        "labels": [],
    }

    manifest: Document = {
        "version": 1,
        "model": "Warning",
        "input": "liquid",
        "output": "atRisk",
        "domain": list(range(161)),
        "budget": 400,
        "prior_trials": 0,
        "alpha": 0.05,
        "context": {
            "observer": 1,
            "entity": 1,
            "information": 0,
            "effective": 0,
            "known": 0,
        },
        "rules": [facility_rule(as_of, limits)],
        "hints": [],
        "dataset": dataset,
        "independent_blocks": blocks,
        "proxy": {
            **proxy,
            "observer": 1,
            "rationale": "Cash and committed credit are known before payroll.",
        },
    }

    return Study(manifest, features, labels)


def evaluate(cli: Path, directory: Path, observations: Study) -> None:
    directory.mkdir()
    manifest = directory / "observations.json"
    data = directory / "observations.csv"
    observations.write_series(data)
    prediction = directory / "prediction.mr"

    with manifest.open("x", encoding="utf-8") as file:
        json.dump(observations.manifest, file, indent=2)
        file.write("\n")

    command: list[str | Path] = [
        cli,
        "research",
        EXPERIMENTS.with_name("watch.mr"),
        "--manifest",
        manifest,
        "--observations",
        data,
        "--emit",
        prediction,
    ]

    subprocess.run(command, check=True)

    for name in ("AboveCut", "BelowCut"):
        subprocess.run([cli, "study", prediction, name], check=True)


def parse_options() -> Options:
    parser = argparse.ArgumentParser(description=__doc__)

    parser.add_argument("--millrace", type=Path, help="Prebuilt CLI")
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        default=ROOT / "target/sundvik-research",
    )
    parser.add_argument(
        "--years",
        type=int,
        default=4,
        help="Independent holdout years after one training year",
    )

    args = parser.parse_args(namespace=Options())

    if args.years < 2 or args.output.exists():
        parser.error("Choose at least two holdout years and a new output directory.")

    return args


def main() -> None:
    args = parse_options()
    cli = executable(args.millrace)
    args.output.mkdir(parents=True)

    panels: list[Panel] = []

    for replicate in range(args.years + 1):
        print(f"Simulating replicate {replicate} of {args.years}", flush=True)

        data = simulate(
            cli,
            args.output / f"year-{replicate}",
            replicate,
            output_format="csv",
            series_only=True,
        )

        panels.append(series(data))

    limits = facility_limits(cli, args.output)

    for name, outcome in OUTCOMES.items():
        print(f"\n{outcome.description}", flush=True)
        evaluate(cli, args.output / name, study(panels, outcome, limits))


if __name__ == "__main__":
    main()
