"""Shared release CLI invocation for the example, research and benchmark."""

import json
import os
import subprocess
from pathlib import Path
from typing import Final, Literal, Optional, TypedDict

from schedule import END, HERE, job

ROOT: Final = HERE.parents[1]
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


def write_job(directory: Path, replicate: int = 0, *, bridge: bool = False) -> Path:
    manifest = directory / "job.json"

    with manifest.open("x", encoding="utf-8") as file:
        json.dump(job(replicate, bridge=bridge), file, indent=2)
        file.write("\n")

    return manifest


def simulation_command(
    cli: Path,
    manifest: Path,
    destination: Path,
    *,
    through: int = END,
    output_format: OutputFormat = "parquet",
    series_only: bool = False,
) -> list[str | Path]:
    return [
        cli,
        "simulate",
        HERE / "sundvik.mr",
        "--manifest",
        manifest,
        "--through",
        str(through),
        "--tables",
        "series" if series_only else ",".join(TABLES),
        "--output-format",
        output_format,
        "-o",
        destination,
        "--quiet",
    ]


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
    manifest = write_job(directory, replicate, bridge=bridge)
    destination = directory / ("bridge" if bridge else "baseline")

    command = simulation_command(
        cli,
        manifest,
        destination,
        output_format=output_format,
        series_only=series_only,
    )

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
