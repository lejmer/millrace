"""Recheck the safety fixtures from their bundles in an empty directory."""

import argparse
import csv
import hashlib
import io
import json
import math
import shutil
import subprocess
import tempfile
from collections.abc import Iterator
from itertools import pairwise
from pathlib import Path
from statistics import fmean
from typing import BinaryIO, Final, NotRequired, Optional, TypedDict

DAY: Final = 86_400
ROOT: Final = Path(__file__).resolve().parents[2]


class Pin(TypedDict):
    bytes: int
    sha256: list[int]


class Runtime(TypedDict):
    engine: str
    arch: str
    os: str
    binary: list[int]


class Header(TypedDict):
    runtime: NotRequired[Runtime]
    embedded: bool
    inputs: list[Pin]


class Arm(TypedDict):
    outputs: dict[str, dict[str, int]]


class Inventory(TypedDict):
    items: list[dict[str, Arm]]


class Forecast(TypedDict):
    known_at: int
    observations: int
    scored: int
    misses: int
    mean_squared_error: float
    persistence_mean_squared_error: float


class Effect(TypedDict):
    baseline: float
    alternative: float
    difference: float
    standard_error: Optional[float]


class Metric(TypedDict):
    name: str
    effect: Effect


class Comparison(TypedDict):
    periods: int
    pairs: int
    metrics: list[Metric]
    changes: list[dict[str, str]]


class Paired(TypedDict):
    comparison: Comparison


def run(
    executable: Path,
    directory: Path,
    *arguments: str | Path,
) -> bytes:
    return subprocess.check_output(
        [executable, *arguments, "--format", "json"],
        cwd=directory,
    )


def read_header(stream: BinaryIO) -> Header:
    assert stream.read(12) == b"MillraceMRB1"

    size = int.from_bytes(stream.read(4), "little")
    if size == 0xFFFF_FFFF:
        size = int.from_bytes(stream.read(8), "little")

    assert size > 0

    raw = stream.read(size)
    assert stream.read(32) == hashlib.sha256(raw).digest()

    header: Header = json.loads(raw)
    assert header["embedded"]

    return header


def compare_captures(native: Path, peer: Path) -> None:
    """Compare sealed jobs without relaxing the CLI's executable identity check."""

    def read(path: Path) -> tuple[Runtime, str, bytes]:
        with path.open("rb") as stream:
            header = read_header(stream)
            body = stream.read()

        runtime = header.pop("runtime")
        return runtime, json.dumps(header, sort_keys=True), body

    local, job, inputs = read(native)
    other, foreign_job, foreign_inputs = read(peer)

    assert local["os"] != other["os"], native.name
    assert local["binary"] != other["binary"], native.name
    assert local["engine"] == other["engine"], native.name
    assert local["arch"] == other["arch"], native.name
    assert job == foreign_job, f"{native.name} sources, job, result digest or input pins differ"
    assert inputs == foreign_inputs, f"{native.name} input bytes differ"
    print(f"{native.name} matches the capture from {other['os']}")


def readings(path: Path) -> Iterator[dict[str, str]]:
    """Read the single embedded CSV directly, with no Millrace imports."""
    with path.open("rb") as stream:
        header = read_header(stream)

        (pin,) = header["inputs"]
        assert pin["bytes"] < 1 << 20

        body = stream.read(pin["bytes"])
        assert len(body) == pin["bytes"] and not stream.read(1)
        assert hashlib.sha256(body).digest() == bytes(pin["sha256"])

    yield from csv.DictReader(io.StringIO(body.decode("utf-8-sig")))


def inventory(executable: Path, path: Path) -> None:
    report: Inventory = json.loads(
        run(executable, path.parent, "study", path, "ReorderEarlier"),
    )

    (case,) = report["items"]
    orders = list(readings(path))

    def demand(day: int) -> int:
        rows = (
            row
            for row in orders
            if int(row["timestamp"]) == day and int(row["published"]) <= day
        )
        return int(max(rows, key=lambda row: int(row["version"]))["requested"])

    monday = demand(DAY)
    tuesday = demand(2 * DAY)
    remaining = max(0, 20 - monday)

    for name, threshold in (("baseline", 5), ("treatment", 8)):
        shipment = 10 if remaining <= threshold else 0
        balance = remaining + shipment - tuesday
        missed = max(0, monday - 20) + max(0, -balance)

        assert case[name]["outputs"] == {
            "delivery": {"int": shipment},
            "closing": {"int": max(0, balance)},
            "missed": {"int": missed},
        }
        print(f"Inventory {name} lost {missed} sales")


def north(executable: Path, path: Path) -> None:
    report: Forecast = json.loads(
        run(executable, path.parent, "study", path, "Valuation"),
    )

    cutoff = 12 * DAY
    assert report["known_at"] == cutoff - 1

    rows = list(readings(path))
    training = {
        int(row["timestamp"]): float(row["last"])
        for row in sorted(rows, key=lambda row: int(row["version"]))
        if int(row["published"]) < cutoff and int(row["timestamp"]) < cutoff
    }

    assert len(training) == report["observations"] == 10

    first = min(training)
    last = max(training)
    drift = math.log(training[last] / training[first]) / (last - first)

    prices = [(last, training[last])]
    prices.extend(
        sorted(
            (int(row["timestamp"]), float(row["last"]))
            for row in rows
            if int(row["timestamp"]) >= cutoff and int(row["version"]) == 0
        ),
    )

    losses: list[float] = []
    baseline: list[float] = []

    for (start, opening), (end, close) in pairwise(prices):
        change = math.log(close / opening)
        losses.append((change - drift * (end - start)) ** 2)
        baseline.append(change**2)

    assert len(losses) == report["scored"] == 3
    assert sum(a > b for a, b in zip(losses, baseline, strict=True)) == report["misses"] == 2

    for expected, observed in (
        (fmean(losses), report["mean_squared_error"]),
        (fmean(baseline), report["persistence_mean_squared_error"]),
    ):
        assert math.isclose(expected, observed, abs_tol=1e-15, rel_tol=0)

    print(f"North mean squared errors {fmean(losses):.12f} and {fmean(baseline):.12f}")


def sundvik(executable: Path, path: Path) -> None:
    report: Paired = json.loads(
        run(executable, path.parent, "compare", path, "RentBuffer"),
    )

    pair = report["comparison"]
    assert pair["periods"] == 365 and pair["pairs"] == 1

    (change,) = pair["changes"]
    assert change == {
        "path": "/economy/substitutions/operators.home.consumption",
        "baseline": "households.consumption.Consumption",
        "alternative": "households.consumption.PrecautionaryConsumption",
    }

    metrics = {row["name"]: row["effect"] for row in pair["metrics"]}

    for name, before, after in (
        ("unpaid_operators", 818, 0),
        ("cut_operators", 4036, 8959),
    ):
        effect = metrics[name]
        assert effect["baseline"] == before
        assert effect["alternative"] == after
        assert effect["difference"] == after - before
        assert effect["standard_error"] is None
        print(f"Sundvik {name} changed from {before} to {after}")


def capture(executable: Path, directory: Path) -> None:
    examples = ROOT / "examples"

    run(
        executable,
        directory,
        "study",
        examples / "tour/inventory.mr",
        "ReorderEarlier",
        "--bundle",
        "inventory.mrb",
        "--embed-inputs",
    )

    run(
        executable,
        directory,
        "study",
        examples / "north/north.mr",
        "Valuation",
        "--estimate",
        "forecast.history.price",
        "--score",
        "future",
        "--bundle",
        "north.mrb",
        "--embed-inputs",
    )

    run(
        executable,
        directory,
        "compare",
        examples / "sundvik/experiments.mr",
        "RentBuffer",
        "--bundle",
        "rent.mrb",
    )


def main() -> None:
    if not __debug__:
        raise RuntimeError("Run without -O so the reconstruction checks are active.")

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)

    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("source", nargs="?", type=Path, help="replay an existing exchange")
    mode.add_argument("--capture", type=Path, help="create a fresh exchange for another host")

    parser.add_argument("--peer", type=Path, help="compare captures from a second OS")
    args = parser.parse_args()

    if args.peer is not None and args.source is None:
        parser.error("--peer requires an existing exchange")

    executable = args.executable.resolve()

    if args.capture is not None:
        destination: Path = args.capture
        destination.mkdir()
        capture(executable, destination.resolve())
        return

    with tempfile.TemporaryDirectory() as temporary:
        directory = Path(temporary)

        if args.source is None:
            capture(executable, directory)
        else:
            for name in ("inventory.mrb", "north.mrb", "rent.mrb"):
                shutil.copyfile(args.source / name, directory / name)

                if args.peer is not None:
                    compare_captures(directory / name, args.peer / name)

        inventory(executable, directory / "inventory.mrb")
        north(executable, directory / "north.mrb")
        sundvik(executable, directory / "rent.mrb")


if __name__ == "__main__":
    main()
