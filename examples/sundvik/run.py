"""Build the CLI and run one Sundvik year, optionally comparing the bridge policy."""

import argparse
import json
import subprocess
from pathlib import Path
from typing import Final, Optional, TypedDict

from audit import reconcile
from schedule import END, HERE
from simulation import ROOT, executable, simulate

MEASURES: Final = {
    "traffic_deferred": "Late export payments",
    "traffic_late_operators": "Late factory payrolls",
    "unpaid_operators": "Late operator rents",
    "cut_operators": "Operator basket cuts",
    "cut_engineers": "Engineer basket cuts",
    "amount_industrial": "North draws (SEK)",
    "amount_retail": "Co-op draws (SEK)",
    "balance_coop": "Closing co-op cash (SEK)",
    "traded_equities": "Shares traded",
}


class Effect(TypedDict):
    baseline: float
    alternative: float
    difference: float
    standard_error: Optional[float]


class Metric(TypedDict):
    name: str
    scale: int
    effect: Effect


class Comparison(TypedDict):
    metrics: list[Metric]


class Report(TypedDict):
    comparison: Comparison


class Options(argparse.Namespace):
    output: Path
    millrace: Optional[Path]
    replicate: int
    csv: bool
    compare: Optional[int]
    bridge: bool
    first: int


def format_metric(label: str, metric: Metric, pairs: int) -> str:
    effect = metric["effect"]
    scale = 10 ** metric["scale"]

    baseline = effect["baseline"] / scale
    bridge = effect["alternative"] / scale
    change = effect["difference"] / scale

    error = effect["standard_error"]
    uncertainty = "—" if pairs < 2 or error is None else f"{error / scale:,.2f}"

    return f"{label:<33} {baseline:>15,.2f} {bridge:>15,.2f} {change:>+15,.2f} {uncertainty:>13}"


def print_comparison(comparison: Comparison, pairs: int, first: int) -> None:
    metrics = {metric["name"]: metric for metric in comparison["metrics"]}
    heading = "{:<33} {:>15} {:>15} {:>15} {:>13}"

    print(f"\nPaired years  {pairs}    Replicates {first}–{first + pairs - 1}")
    print(heading.format("Annual mean", "Base", "Bridge", "Change", "Paired SE"))

    for name, label in MEASURES.items():
        print(format_metric(label, metrics[name], pairs))


def compare(cli: Path, directory: Path, pairs: int, first: int) -> None:
    command: list[str | Path] = [
        cli,
        "compare",
        HERE / "sundvik.mr",
        "--manifest",
        directory / "job.json",
        "--against",
        HERE / "bridge.json",
        "--through",
        str(END),
        "--format",
        "json",
        "--replicates",
        str(pairs),
        "--first-replicate",
        str(first),
    ]

    result = subprocess.run(command, check=True, stdout=subprocess.PIPE)
    report: Report = json.loads(result.stdout)

    with (directory / "comparison.json").open("x", encoding="utf-8") as file:
        json.dump(report, file, indent=2)
        file.write("\n")

    print_comparison(report["comparison"], pairs, first)


def parse_options() -> Options:
    parser = argparse.ArgumentParser(description=__doc__)

    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        default=ROOT / "target/sundvik",
        help="New run directory (default target/sundvik)",
    )
    parser.add_argument("--millrace", type=Path, help="Use this prebuilt CLI, skipping Cargo")
    parser.add_argument("--replicate", type=int, default=0, help="Single-year path index")
    parser.add_argument("--csv", action="store_true", help="Write CSV and reconcile the ledgers")

    policy = parser.add_mutually_exclusive_group()

    policy.add_argument("--compare", type=int, metavar="PAIRS", help="Also run paired policy years")
    policy.add_argument("--bridge", action="store_true", help="Export the enlarged facility alone")
    parser.add_argument("--first", type=int, default=10, help="First paired replicate")

    args = parser.parse_args(namespace=Options())

    if args.replicate < 0 or args.first < 0 or (args.compare is not None and args.compare < 1):
        parser.error("Use nonnegative replicate indices and a positive number of pairs.")

    if args.output.exists():
        parser.error("Choose a new directory with -o to preserve the existing run.")

    return args


def main() -> None:
    args = parse_options()
    cli = executable(args.millrace)

    data = simulate(
        cli,
        args.output,
        args.replicate,
        output_format="csv" if args.csv else "parquet",
        bridge=args.bridge,
    )

    if args.csv:
        reconcile(data)

    if args.compare is not None:
        print(f"Comparing {args.compare} paired annual paths…", flush=True)
        compare(cli, args.output, args.compare, args.first)

    print(f"Run files    {args.output.resolve()}")


if __name__ == "__main__":
    main()
