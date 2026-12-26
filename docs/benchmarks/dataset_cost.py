"""Measure the whole release CLI with compact history, including publication."""
import ctypes
import json
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter

from circulation import CLI, DAY, MODEL, manifest


def peak_bytes(proc):
    if os.name == "nt":
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD),
                        ("peak", ctypes.c_size_t), ("rest", ctypes.c_size_t * 7)]

        counters = Counters()
        proc.wait()
        # CPython keeps the process handle open until the Popen object is released.
        if not ctypes.windll.psapi.GetProcessMemoryInfo(
                wintypes.HANDLE(int(proc._handle)), ctypes.byref(counters), ctypes.sizeof(counters)):
            raise ctypes.WinError()
        return counters.peak
    _, status, usage = os.wait4(proc.pid, 0)
    proc.returncode = os.waitstatus_to_exitcode(status)
    return usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)


def sample(days, mode):
    with TemporaryDirectory() as directory:
        root = Path(directory)
        job = manifest(root, "compact")
        # Extend only the synthetic benchmark grant for the millennium stress case.
        if days * DAY > 4_000_000_000:
            body = json.loads(job.read_bytes())
            for issue in body["scenario"]["market"]["provider"]["issues"]:
                issue["until"] = (days + 1) * DAY  # Includes the pending next wage.
            job.write_text(json.dumps(body), encoding="utf-8")
        target = root / "data"
        args = [CLI, "simulate", MODEL, "--manifest", job, "--through", str(days * DAY - 1),
                "--format=json"]
        if mode != "none":
            args.extend(["-o", target])
        if mode == "csv":
            args.append("--output-format=csv")
        if mode == "payments":
            args.append("--tables=payments")
        # A file avoids blocking on a full stdout pipe while waiting for peak RSS.
        with (root / "out.json").open("wb") as out:
            start = perf_counter()
            with subprocess.Popen(args, stdout=out) as proc:
                peak = peak_bytes(proc)
                assert proc.returncode == 0, proc.returncode
            elapsed = perf_counter() - start
        report = (root / "out.json").read_bytes()
        assert json.loads(report)["summary"]["state"] == [{"Int": days}, {"Int": days}]
        size = 0
        if mode != "none":
            doc = json.loads((target / "manifest.json").read_bytes())
            assert next(t for t in doc["tables"] if t["name"] == "payments")["rows"] == days * 2
            size = sum(f.stat().st_size for f in target.iterdir())
        return report, elapsed * 1000, peak / 2**20, size


if __name__ == "__main__":
    print("days mode min_ms median_ms max_ms max_peak_MiB bytes")
    for days in (3650, 36500, 365000):
        control = None
        for mode in ("none", "parquet", "payments", "csv"):
            samples = [sample(days, mode) for _ in range(3)]
            control = control or samples[0][0]
            assert all(s[0] == control for s in samples)
            times = [s[1] for s in samples]
            print(days, mode, round(min(times), 1), round(median(times), 1),
                  round(max(times), 1), round(max(s[2] for s in samples), 2),
                  samples[0][3], flush=True)
