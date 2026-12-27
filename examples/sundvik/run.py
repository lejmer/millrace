"""Build the CLI and run one Sundvik year, optionally comparing the bridge policy."""

import argparse
import json
import os
from pathlib import Path
import subprocess

from schedule import END, HERE, job


ROOT = HERE.parents[1]
TABLES = (
    "series,payments,final_balances,final_state,positions,trades,trade_events,"
    "orders,institutional_events,credit_desks,open_loans,workshops"
)


def executable(path):
    if path:
        return Path(path).resolve(strict=True)
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "millrace-cli"],
                   cwd=ROOT, check=True)
    folder = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    return ROOT / folder / "release" / ("millrace.exe" if os.name == "nt" else "millrace")


def save(path, data):
    with path.open("x", encoding="utf-8") as file:
        json.dump(data, file, indent=2)
        file.write("\n")


def simulate(cli, directory, replicate, csv=False, series_only=False, bridge=False):
    directory.mkdir(parents=True, exist_ok=False)
    manifest = directory / "job.json"
    scenario = job(replicate)
    if bridge:
        # Only the single changed term from the paired study is supported here.
        policy = json.loads((HERE / "bridge.json").read_text(encoding="utf-8"))
        path = "/economy/services/desks/northLine/ceiling"
        if set(policy["changes"]) != {path}:
            raise ValueError("Expected the payroll ceiling intervention")
        scenario["economy"]["services"]["desks"]["northLine"]["ceiling"] = policy["changes"][path]
        scenario["economy"]["metrics"]["arm"] = policy["arm"]
    save(manifest, scenario)
    data = directory / ("bridge" if bridge else "baseline")
    subprocess.run([
        cli, "simulate", HERE / "sundvik.mr", "--manifest", manifest,
        "--through", str(END), "--tables", "series" if series_only else TABLES,
        "--output-format", "csv" if csv else "parquet", "-o", data, "--quiet",
    ], check=True, stdout=subprocess.DEVNULL if series_only else None)
    return data


def compare(cli, directory, pairs, first):
    result = subprocess.run([
        cli, "compare", HERE / "sundvik.mr", "--manifest", directory / "job.json",
        "--against", HERE / "bridge.json", "--through", str(END), "--format", "json",
        "--replicates", str(pairs), "--first-replicate", str(first),
    ], check=True, stdout=subprocess.PIPE)
    report = json.loads(result.stdout)
    save(directory / "comparison.json", report)
    comparison = report["comparison"]
    metrics = {m["name"]: m for m in comparison["metrics"]}
    print(f"\nPaired years  {pairs}    Replicates {first}–{first + pairs - 1}")
    print(f"{'Annual mean':<33} {'Base':>15} {'Bridge':>15} {'Change':>15} {'Paired SE':>13}")
    for name, label in (
        ("traffic_deferred", "Late export payments"),
        ("traffic_late_operators", "Late factory payrolls"),
        ("unpaid_operators", "Late operator rents"),
        ("cut_operators", "Operator basket cuts"),
        ("cut_engineers", "Engineer basket cuts"),
        ("amount_industrial", "North draws (SEK)"),
        ("amount_retail", "Co-op draws (SEK)"),
        ("balance_coop", "Closing co-op cash (SEK)"),
        ("traded_equities", "Shares traded"),
    ):
        m = metrics[name]
        effect = m["effect"]
        scale = 10 ** m["scale"]
        values = [effect[k] / scale for k in ("baseline", "alternative", "difference")]
        se = effect["standard_error"]
        uncertainty = "—" if pairs < 2 or se is None else f"{se / scale:,.2f}"
        print(f"{label:<33} {values[0]:>15,.2f} {values[1]:>15,.2f} {values[2]:>+15,.2f} {uncertainty:>13}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-o", "--output", type=Path, default=ROOT / "target/sundvik",
                        help="New run directory (default target/sundvik)")
    parser.add_argument("--millrace", help="Use this prebuilt CLI, skipping Cargo")
    parser.add_argument("--replicate", type=int, default=0, help="Single-year path index")
    parser.add_argument("--csv", action="store_true", help="Write CSV and reconcile the ledgers")
    policy = parser.add_mutually_exclusive_group()
    policy.add_argument("--compare", type=int, metavar="PAIRS", help="Also run paired policy years")
    policy.add_argument("--bridge", action="store_true", help="Export the enlarged facility alone")
    parser.add_argument("--first", type=int, default=10, help="First paired replicate")
    args = parser.parse_args()
    if args.replicate < 0 or args.first < 0 or (args.compare is not None and args.compare < 1):
        parser.error("Use nonnegative replicate indices and a positive number of pairs.")
    if args.output.exists():
        parser.error("Choose a new directory with -o to preserve the existing run.")

    cli = executable(args.millrace)
    data = simulate(cli, args.output, args.replicate, args.csv, bridge=args.bridge)
    if args.csv:
        from audit import reconcile

        reconcile(data)
    if args.compare:
        print(f"Comparing {args.compare} paired annual paths…", flush=True)
        compare(cli, args.output, args.compare, args.first)
    print(f"Run files    {args.output.resolve()}")


if __name__ == "__main__":
    main()
