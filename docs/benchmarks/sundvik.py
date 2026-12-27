"""Time the same Sundvik manifest up to January and December, checking replay."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from ux19 import peak_mib

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "examples/sundvik"))
from run import ROOT, TABLES, executable, save
from schedule import DAY, HERE, job


def measure(cli, manifest, days, destination):
    command = [
        cli, "simulate", HERE / "sundvik.mr", "--manifest", manifest,
        "--through", str(days * DAY - 1), "--tables", TABLES, "-o", destination, "--quiet",
    ]
    peak = None
    start = time.perf_counter()
    with subprocess.Popen(command, stdout=subprocess.DEVNULL) as child:
        while child.poll() is None:
            try:
                current = peak_mib(child)
            except OSError:
                current = None
            if current is not None:
                peak = max(peak or 0, current)
            time.sleep(0.025)
        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, command)
    seconds = time.perf_counter() - start
    report = json.loads((destination / "manifest.json").read_text(encoding="utf-8"))
    if report["status"] != "completed" or report["metadata"]["end_tick"] != days * DAY - 1:
        raise RuntimeError("Incomplete simulation")
    tables = sorted(destination.glob("*.parquet"))
    if len(tables) != 21:
        raise RuntimeError("Unexpected table count")
    steps = report["metadata"]["evidence"]["accepted_steps"]
    size = sum(table.stat().st_size for table in tables)
    print(f"{seconds:.3f} s    {peak if peak else 'n/a'} MiB    {steps} steps    {size} bytes", flush=True)
    return {table.name: hashlib.sha256(table.read_bytes()).digest() for table in tables}


def main():
    cli = executable(sys.argv[1] if len(sys.argv) > 1 else None)
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as temp:
        manifest = Path(temp) / "job.json"
        save(manifest, job())
        for days in (31, 365):
            print(f"{days} days, warmup first")
            reference = measure(cli, manifest, days, Path(temp) / f"{days}-warmup")
            for sample in range(3):
                if measure(cli, manifest, days, Path(temp) / f"{days}-{sample}") != reference:
                    raise RuntimeError("Parquet replay mismatch")


if __name__ == "__main__":
    main()
