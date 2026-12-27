"""Generate and score a liquidity warning against fresh Sundvik years."""

import argparse
from datetime import date
from pathlib import Path
import subprocess

from audit import require, series
from run import executable, save, simulate
from schedule import HERE, START, job


# Use the same rule and calendar for both outcomes. The labels arrive on different days.
OUTCOMES = {
    "payroll": ("North misses payroll on the 23rd", 3, "traffic_late_operators", 0),
    "spending": ("More than 1500 operator households cut their basket on the 25th", 5, "cut_operators", 1500),
}


def study(panels, outcome_name):
    label, horizon, metric, boundary = OUTCOMES[outcome_name]
    # One synthetic day index per calendar day. Never join across years.
    proxy = {
        "predictor": "North cash on the 20th, whole SEK millions",
        "outcome": label,
        "population": "Sundvik baseline months",
        "horizon": horizon,
    }
    dataset = dict(proxy, adapter=1, independent_holdout=False, unit="int",
                   vintage="sundvik-2025", split=365, as_of=365 * len(panels),
                   missing="Reject", decisions=[], features=[], labels=[])
    blocks = []
    for index, panel in enumerate(panels):
        for month in range(1, 13):
            day = (date(2025, month, 20) - START).days
            decision = 365 * index + day
            outcome = decision + proxy["horizon"]
            if index and month == 1:
                blocks.append(decision)
            cash = panel["balance_north"][day] // 100_000_000
            observed = panel[metric][day + horizon]
            dataset["decisions"].append(decision)
            dataset["features"].append(dict(event=decision, available=decision, revision=1, value=cash))
            dataset["labels"].append(dict(event=outcome, available=outcome, revision=1, value=int(observed > boundary)))

    limit = job()["economy"]["services"]["desks"]["northLine"]["ceiling"]
    require(limit % 100_000_000 == 0, "Facility must be integral SEK millions for this proxy")
    line = limit // 100_000_000
    rule = dict(id="coast.facility", revision=1, target="facility", category="institutional",
                statement="Maximum draw in whole SEK millions", unit="int",
                rationale="The lender rejects an oversized request in full.",
                origin="Sundvik Coast Bank", value={"Integer": line},
                start=0, end=dataset["as_of"] + 1, available=0,
                alternatives=[line, 65], evidence=["terms.json northLine"])
    return dict(version=1, model="Warning", input="liquid", output="atRisk",
                domain=list(range(161)), budget=400, prior_trials=0, alpha=0.05,
                context=dict(observer=1, entity=1, information=0, effective=0, known=0),
                rules=[rule], hints=[], dataset=dataset, independent_blocks=blocks,
                proxy=dict(proxy, observer=1, rationale="Cash and committed credit are known before payroll."))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--millrace", help="Prebuilt CLI")
    parser.add_argument("-o", "--output", type=Path, default=HERE.parents[1] / "target/sundvik-research")
    parser.add_argument("--years", type=int, default=4, help="Independent holdout years after one training year")
    args = parser.parse_args()
    if args.years < 2 or args.output.exists():
        parser.error("Choose at least two holdout years and a new output directory.")
    cli = executable(args.millrace)
    args.output.mkdir(parents=True)
    panels = []
    for replicate in range(args.years + 1):
        print(f"Simulating replicate {replicate} of {args.years}", flush=True)
        data = simulate(cli, args.output / f"year-{replicate}", replicate, csv=True, series_only=True)
        panels.append(series(data))

    for name in OUTCOMES:
        evaluate(cli, args.output / name, study(panels, name))


def evaluate(cli, directory, observations):
    print(f"\n{observations['dataset']['outcome']}", flush=True)
    directory.mkdir()
    manifest = directory / "observations.json"
    save(manifest, observations)
    prediction = directory / "prediction.mr"
    subprocess.run([cli, "research", HERE / "watch.mr", "--manifest", manifest,
                    "--emit", prediction], check=True)
    for name in ("AboveCut", "BelowCut"):
        subprocess.run([cli, "study", prediction, name], check=True)


if __name__ == "__main__":
    main()
