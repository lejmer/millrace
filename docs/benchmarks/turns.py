"""Compare the source-wired cash loop with the independent numeric control."""

from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import subprocess

from circulation import CLI, DAYS, DAY, MODEL, ROOT, manifest

SOURCE = ROOT / "docs/language/examples/turns.mr"
PINS = ROOT / "examples/dynamics/turns.json"


def run(source, job, days, *options):
    return subprocess.check_output([
        CLI, "simulate", source, "--manifest", job, "--through", str(days * DAY - 1),
        "--locale=en", "--color=never", *options,
    ])


def history(data):
    doc = json.loads(data)
    meta = doc["metadata"]
    actors = [name.lower().replace("household", "family") for name in meta["actors"]]
    accounts = [actors[a["owner"]] for a in meta["accounts"]]
    cash = {accounts[i]: a["opening"] for i, a in enumerate(meta["accounts"])}
    payments, daily = [], []
    for item in doc["items"]:
        record = item["record"]
        effect = record["outcome"]
        if not isinstance(effect, dict) or "Payment" not in effect:
            continue
        p = effect["Payment"]
        payer, recipient = accounts[p["from"]], accounts[p["to"]]
        amount = p["amount"]
        assert record["at"] == {"tick": len(payments) * (DAY // 2), "batch": 0}
        assert actors[meta["routes"][record["route"]]["recipient"]] == payer
        payments.append((payer, recipient, amount, p["accepted"]))
        if p["accepted"]:
            cash[payer] -= amount
            cash[recipient] += amount
        assert min(cash.values()) >= 0 and sum(cash.values()) == 1000
        if len(payments) % 2 == 0:
            daily.append((cash["firm"], cash["family"]))
    summary = doc["summary"]
    assert summary["balances"] == [cash[a] for a in accounts]
    assert summary["pending"] == 1
    assert summary["state"] == [{"Int": len(daily)}] * 2
    return payments, daily


def verify(directory):
    for regular, reduced, days, terminal in [
        (4, 1, DAYS, (900, 100)), (10, 1, DAYS, (200, 800)), (4, 4, 1, (700, 300))
    ]:
        model = directory / "turns.mr"
        model.write_text(SOURCE.read_text(encoding="utf-8").replace(
            "regular = 4", f"regular = {regular}, reduced = {reduced}"
        ), encoding="utf-8")
        ref = manifest(directory, "full", 100 * regular, 100 * reduced)
        expected = history(run(MODEL, ref, days, "--format=json"))
        actual = run(model, PINS, days, "--format=json")
        payments, daily = history(actual)
        assert len(payments) == days * 2 and daily[-1] == terminal
        assert (payments, daily) == expected
        if reduced == 4:
            assert not payments[-1][-1]
        image = directory / f"restart-{regular}-{reduced}.mrc"
        run(model, PINS, days, "-q", "--pause-after", str((days // 2) * DAY), "0", "--save", image)
        assert run(model, PINS, days, "--format=json", "--resume", image) == actual
        print(len(payments), "attempts,", len(daily), "daily balances, restart OK", terminal)


def measure(directory):
    print("days layout checkpoint_bytes median_ms min_ms max_ms")
    for days in (365, 3650, 36500):
        for model, config in [(MODEL, manifest(directory, "full")), (SOURCE, PINS)]:
            image = directory / f"full-{model.stem}-{days}.mrc"
            run(model, config, days, "-q", "--save", image)
            samples = []
            for _ in range(5):
                start = perf_counter()
                run(model, config, days, "-q")
                samples.append(1000 * (perf_counter() - start))
            print(days, model.stem, image.stat().st_size,
                  f"{median(samples):.2f} {min(samples):.2f} {max(samples):.2f}")


if __name__ == "__main__":
    with TemporaryDirectory() as work:
        verify(Path(work))
        measure(Path(work))
