"""Time the same Sundvik manifest up to January and December, checking replay."""

import hashlib
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Final, Optional

from ux19 import peak_mib

# Keep the example runnable without installing a package.
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "examples/sundvik"))

from schedule import DAY, DAYS
from simulation import ROOT, completed_run, executable, simulation_command, write_job

POLL_SECONDS: Final = 0.025
TABLE_COUNT: Final = 21

type Checksums = dict[str, bytes]


def monitor(command: list[str | Path]) -> Optional[float]:
    peak: Optional[float] = None

    with subprocess.Popen(command, stdout=subprocess.DEVNULL) as child:
        while child.poll() is None:
            try:
                current = peak_mib(child)
            except OSError:
                # The process can exit between polling and sampling.
                current = None

            if current is not None:
                peak = max(peak or 0, current)

            time.sleep(POLL_SECONDS)

        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, command)

    return peak


def measure(cli: Path, manifest: Path, days: int, destination: Path) -> Checksums:
    through = days * DAY - 1
    command = simulation_command(cli, manifest, destination, through=through)

    start = time.perf_counter()
    peak = monitor(command)
    seconds = time.perf_counter() - start

    metadata = completed_run(destination, through)
    tables = sorted(destination.glob("*.parquet"))

    if len(tables) != TABLE_COUNT:
        raise RuntimeError(f"Expected {TABLE_COUNT} Parquet tables, found {len(tables)}")

    memory = "n/a" if peak is None else str(peak)
    steps = metadata["evidence"]["accepted_steps"]
    size = sum(table.stat().st_size for table in tables)

    print(
        f"{seconds:.3f} s    {memory} MiB    {steps} steps    {size} bytes",
        flush=True,
    )

    checksums: Checksums = {}

    for table in tables:
        with table.open("rb") as file:
            checksums[table.name] = hashlib.file_digest(file, "sha256").digest()

    return checksums


def main() -> None:
    cli = executable(Path(sys.argv[1]) if len(sys.argv) > 1 else None)
    target = ROOT / "target"
    target.mkdir(exist_ok=True)

    with tempfile.TemporaryDirectory(dir=target) as temp:
        directory = Path(temp)
        manifest = write_job(directory)

        for days in (31, DAYS):
            print(f"{days} days, warmup first")
            reference = measure(cli, manifest, days, directory / f"{days}-warmup")

            for sample in range(3):
                actual = measure(cli, manifest, days, directory / f"{days}-{sample}")

                if actual != reference:
                    raise RuntimeError(f"Parquet replay mismatch for {days} days, sample {sample}")


if __name__ == "__main__":
    main()
