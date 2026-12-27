"""Shared release CLI invocation for the example, research and benchmark."""

import json
import os
import subprocess
from datetime import date
from pathlib import Path
from typing import Final, Literal, Optional, TypedDict

ROOT: Final = Path(__file__).resolve().parents[3]
EXPERIMENTS: Final = ROOT / "examples/sundvik/experiments.mr"

# Independent expectations for the exported 2025 daily series.
START: Final = date(2025, 1, 1)
DAYS: Final = 365
SECOND: Final = 1_000_000
DAY: Final = 86_400 * SECOND
END: Final = DAYS * DAY - 1

TABLES: Final = (
    "series",
    "payments",
    "final_balances",
    "final_state",
    "positions",
    "trades",
    "trade_events",
    "orders",
    "institutional_events",
    "credit_desks",
    "open_loans",
    "workshops",
)

type OutputFormat = Literal["csv", "parquet"]


class Evidence(TypedDict):
    accepted_steps: int


class Metadata(TypedDict):
    end_tick: int
    pending: int
    evidence: Evidence


class Manifest(TypedDict):
    status: str
    metadata: Metadata


def executable(path: Optional[Path] = None) -> Path:
    if path is not None:
        return path.resolve(strict=True)

    subprocess.run(
        ["cargo", "build", "--locked", "--release", "-p", "millrace-cli"],
        cwd=ROOT,
        check=True,
    )

    folder = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    binary = "millrace.exe" if os.name == "nt" else "millrace"

    return ROOT / folder / "release" / binary


def simulation_command(
    cli: Path,
    destination: Path,
    *,
    through: Optional[int] = None,
    output_format: OutputFormat = "parquet",
    series_only: bool = False,
) -> list[str | Path]:
    command: list[str | Path] = [
        cli,
        "simulate",
        EXPERIMENTS,
        "--tables",
        "series" if series_only else ",".join(TABLES),
        "--output-format",
        output_format,
        "-o",
        destination,
        "--quiet",
    ]

    if through is not None:
        command.extend(["--through", str(through)])

    return command


def simulate(
    cli: Path,
    directory: Path,
    replicate: int,
    *,
    output_format: OutputFormat = "parquet",
    series_only: bool = False,
    bridge: bool = False,
) -> Path:
    directory.mkdir(parents=True, exist_ok=False)
    destination = directory / ("bridge" if bridge else "baseline")

    command = simulation_command(
        cli,
        destination,
        output_format=output_format,
        series_only=series_only,
    )

    command.extend(["--replicate", str(replicate)])

    if bridge:
        command.extend(["--experiment", "PayrollBridge"])

    if not series_only or replicate == 0:
        command.extend(["--emit-job", directory / "job.json"])

    subprocess.run(
        command,
        check=True,
        stdout=subprocess.DEVNULL if series_only else None,
    )

    return destination


def completed_run(directory: Path, through: int = END) -> Metadata:
    manifest: Manifest = json.loads((directory / "manifest.json").read_text(encoding="utf-8"))
    metadata = manifest["metadata"]

    if manifest["status"] != "completed" or metadata["end_tick"] != through:
        raise ValueError(f"Expected a complete simulation through tick {through}")

    return metadata
