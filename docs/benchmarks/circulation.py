"""Verify the circulating cash example and measure its CLI and checkpoint costs."""

import json
import os
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter


ROOT = Path(__file__).resolve().parents[2]
CLI = ROOT / "target/release" / ("millrace.exe" if os.name == "nt" else "millrace")
MODEL = ROOT / "examples/dynamics/circulation.mr"
DAY = 86400
YEARS = 10
DAYS = YEARS * 365


def manifest(directory, mode, regular=400, reduced=100):
    job = json.loads(MODEL.with_suffix(".json").read_bytes())
    household = job["bindings"][1]["parameters"]
    household["regular"]["Money"]["minor"] = regular
    household["reduced"]["Money"]["minor"] = reduced

    if mode != "full":
        job["scenario"]["retention"] = {"Required": {"archive": [], "trace": mode == "trace"}}

    path = directory / f"{mode}-{regular}-{reduced}.json"
    path.write_text(json.dumps(job), encoding="utf-8")
    return path


def run(path, days, *options):
    # The upper bound is inclusive. Stop just before the next wage.
    return subprocess.check_output([
        CLI, "simulate", MODEL, "--manifest", path, "--through", str(days * DAY - 1),
        "--locale=en", "--color=never", *options,
    ])


def check_path(data, cycle, prefix=()):
    """Compare every payment against a hand-worked sequence in minor units."""
    doc = json.loads(data)
    cash = [1000, 0]
    payments = 0

    for item in doc["items"]:
        record = item["record"]
        effect = record["outcome"]
        if not isinstance(effect, dict) or "Payment" not in effect:
            continue

        day, payer = divmod(payments, 2)
        amounts = prefix[day] if day < len(prefix) else cycle[(day - len(prefix)) % len(cycle)]
        amount = amounts[payer]
        assert record["at"] == {"tick": payments * (DAY // 2), "batch": 0}
        assert record["route"] == payer
        assert effect["Payment"] == {
            "from": payer, "to": 1 - payer, "amount": amount, "accepted": True
        }, (day, payer, effect)
        cash[payer] -= amount
        cash[1 - payer] += amount
        assert min(cash) >= 0 and sum(cash) == 1000
        payments += 1

    summary = doc["summary"]
    assert payments == 2 * DAYS and summary["balances"] == cash
    assert summary["state"] == [{"Int": DAYS}, {"Int": DAYS}]
    assert summary["pending"] == 1 and summary["tick"] == DAYS * DAY - 1
    return summary


def replay(directory, path):
    full = run(path, DAYS, "--format=json")
    image = directory / (path.stem + ".mrc")
    cut = str((DAYS // 2 - 1) * DAY)
    run(path, DAYS, "-q", "--pause-after", cut, "0", "--save", image)
    resumed = run(path, DAYS, "--format=json", "--resume", image)
    assert resumed == full, path.stem
    return full


def verify(directory):
    baseline = replay(directory, manifest(directory, "full"))
    summary = check_path(baseline, [(300, 100), (300, 400), (300, 400)])
    assert summary["balances"] == [900, 100]

    # Four low spending days exhaust the firm's capacity to pay the high wage.
    changed = replay(directory, manifest(directory, "full", regular=1000))
    result = check_path(changed, [(100, 100)], [(300, 100)] * 4)
    assert result["balances"] == [200, 800]
    print(f"Verified {DAYS * 2} payments per arm and exact restart.")
    print("Final cash in SEK minor units (firm, household)")
    print("Baseline       ", summary["balances"])
    print("Changed policy ", result["balances"])

    for mode in ("trace", "compact"):
        report = json.loads(replay(directory, manifest(directory, mode)))
        if mode == "trace":
            assert report["items"] == json.loads(baseline)["items"]
            assert report["summary"] == summary
        else:
            assert not report["items"]
            assert report["summary"] == dict(summary, records=0)

    # A refused debit still counts as an attempt. The next wage remains due.
    refused = manifest(directory, "full", reduced=400)
    first = json.loads(run(refused, 1, "--format=json"))
    assert first["summary"]["balances"] == [700, 300]
    assert first["summary"]["state"] == [{"Int": 1}, {"Int": 1}]
    assert first["summary"]["pending"] == 1
    assert any(item["record"]["outcome"] == {
        "Payment": {"from": 1, "to": 0, "amount": 400, "accepted": False}
    } for item in first["items"])


def measure(directory):
    print("mode days checkpoint_bytes median_ms min_ms max_ms")
    for mode in ("full", "trace", "compact"):
        path = manifest(directory, mode)
        for days in (365, 3650, 36500):
            image = directory / f"{mode}-{days}.mrc"
            run(path, days, "-q", "--save", image)
            samples = []
            for _ in range(5):
                start = perf_counter()
                run(path, days, "-q")
                samples.append(1000 * (perf_counter() - start))
            print(mode, days, image.stat().st_size,
                  f"{median(samples):.2f} {min(samples):.2f} {max(samples):.2f}")


def measure_market(directory):
    """Hold the order stream constant and vary only the stop tick."""
    job = json.loads((ROOT / "examples/markets/fund.json").read_bytes())
    scenario = job["scenario"]
    scenario["retention"] = {"Required": {"archive": [], "trace": False}}
    routes = {r["name"]: i for i, r in enumerate(scenario["routes"])}
    order_routes = [routes["Offer"], routes["Rebalance"]]
    scenario["events"] = [e for e in scenario["events"] if e["route"] in order_routes]
    assert len(scenario["events"]) == 2
    scenario["work_limit"] = 1000000
    scenario["accounts"][0]["opening"] = 30000000
    market = scenario["market"]
    for grant in market["provider"]["issues"]:
        grant["until"] = 200000
    market["venues"][0]["sessions"] = [[1, 200000]]
    market["positions"][1]["opening"] = 10000
    job["bindings"] = []
    for i in order_routes:
        actions = scenario["routes"][i]["actions"]
        order = actions[0]["effect"]["Market"]["Place"]
        order["quantity"] = {"Literal": {"Shares": {"asset": 1, "units": 1}}}
        order["limit"] = {"Literal": {"Price": {"asset": 1, "unit": 0, "minor": 2400}}}
        actions.append({"effect": {"Send": {"route": i, "delay": 10, "fields": []}}})
    path = directory / "market.json"
    path.write_text(json.dumps(job), encoding="utf-8")

    print("settled_trades full_checkpoint bounded_checkpoint segment_bytes json_bytes")
    for n in (1, 100, 10000):
        image = directory / f"fills-{n}.mrc"
        data = subprocess.check_output([
            CLI, "simulate", ROOT / "docs/language/examples/rebalancing.mr",
            "--manifest", path, "--through", str(10 * n), "--save", image, "--format=json",
        ])
        report = json.loads(data)
        state = report["summary"]
        trades = state["market"]["trades"]
        assert not report["items"] and state["pending"] == 2
        assert state["balances"] == [30000000 - 2405 * n, 2400 * n, 5 * n, 10000, 0]
        assert len(trades) == n
        for i, trade in enumerate(trades):
            assert trade["quantity"] == 1 and trade["price"] == 2400
            assert trade["filled"] == {"tick": 10 * i + 2, "batch": 0}
            assert trade["settled"] == {"tick": 10 * i + 7, "batch": 0}
        archive = directory / f"trades-{n}"
        cut = directory / f"bounded-{n}.mrc"
        command = [
            CLI, "simulate", ROOT / "docs/language/examples/rebalancing.mr",
            "--manifest", path, "--through", str(10 * n), "--format=json",
            "--trade-archive", archive,
        ]
        bounded = subprocess.check_output([*command, "--save", cut])
        assert bounded == data
        assert subprocess.check_output([*command, "--resume", cut]) == data
        segment = archive / "venue-0.mrt"
        old_size = segment.stat().st_size
        assert subprocess.check_output([*command, "--resume", archive / "start.mrc"]) == data
        assert segment.stat().st_size == old_size
        assert cut.stat().st_size < 512
        print(n, image.stat().st_size, cut.stat().st_size, old_size, len(data))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O to enable the correctness checks.")
    with TemporaryDirectory() as work:
        verify(Path(work))
        measure(Path(work))
        measure_market(Path(work))
