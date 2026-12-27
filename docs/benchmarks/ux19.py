"""Reproduce the UX1.9 walkthrough on a release build, from the repository root.

Report friction as observations, so that fixes change the measurements.
Assertions check economic answers and replay, never a particular wording.
"""
import ctypes
import hashlib
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Optional

EXE = sys.argv[1] if len(sys.argv) > 1 else "target/release/millrace"
CREDIT = "examples/research/credit.mr"
STUDY = "docs/language/examples/rebalancing.mr"
FUNDING = ["simulate", "examples/dynamics/funding.mr", "--through", "57720"]
MARKET = ["simulate", STUDY, "--manifest", "examples/markets/fund.json", "--through", "12"]
ECONOMY = ["compare", "examples/dynamics/sectors.mr", "--against", "examples/dynamics/tight.json"]
EXPLAIN = ECONOMY + ["--explain"]
CASES = {"funding": FUNDING, "market": MARKET, "economy": ECONOMY, "explain": EXPLAIN}


def invoke(args, expected=0):
    result = subprocess.run([EXE, "--locale", "en", *args], capture_output=True, timeout=90)
    if expected is not None and result.returncode != expected:
        raise RuntimeError(args, result.returncode, result.stderr[:300])
    return result


def document(args):
    result = json.loads(invoke([*args, "--format", "json"]).stdout)
    assert result["v"] == 1
    return result


def events(args):
    result = invoke([*args, "--format", "jsonl", "--diagnostic-format", "json"], expected=None)
    frames = [json.loads(line) for line in result.stdout.splitlines()]
    assert all(f["v"] == 1 for f in frames)
    assert frames[0]["event"] == "started" and frames[-1]["event"] == "finished"
    return result, frames


def walkthrough(folder):
    for source in (FUNDING[1], MARKET[1], "examples/markets/session.mr", ECONOMY[1]):
        lines = invoke(["check", source, "-v"]).stdout.decode().splitlines()
        suggestions = [line.split()[1:] for line in lines if line.startswith("    millrace inspect ")]
        failed = [args[-1] for args in suggestions if invoke(args, None).returncode]
        print("inspect suggestions", source, len(suggestions), "failed", failed)

    for name, args in CASES.items():
        doc = document(args)
        result, stream = events(args)
        assert result.returncode == 0 and stream[-1]["success"]
        summary, = [f["summary"] for f in stream if f["event"] == "summary"]
        assert summary == doc.get("summary", doc)
        if "items" in doc:
            assert doc["items"] == [f["item"] for f in stream if f["event"] == "result"]
            assert doc["metadata"] == next(f["metadata"] for f in stream if f["event"] == doc["command"])

        for locale in ("en", "sv"):
            narrow = [*args, "--width", "42", "--color", "never"]
            text = subprocess.check_output([EXE, "--locale", locale, *narrow]).decode()
            machine = subprocess.check_output([EXE, "--locale", locale, *narrow, "--format", "json"])
            assert json.loads(machine) == doc and "\x1b" not in text
            # The selected transcripts use single-column characters.
            long = [line for line in text.splitlines() if len(line) > 42]
            assert not long, long
            print(name, locale, "over 42", len(long), "widest", max(map(len, text.splitlines())))

    funding = document(FUNDING)
    at_deadline = [item["record"]["outcome"] for item in funding["items"]
                   if item["record"]["at"] == {"tick": 57600, "batch": 1}]
    assert {"Record": {"Bool": True}} in at_deadline
    assert {"Record": {"Money": {"unit": 0, "minor": 10000}}} in at_deadline
    assert funding["summary"]["balances"][1] == 15000

    trade, = document(MARKET)["summary"]["market"]["trades"]
    assert (trade["filled"]["tick"], trade["settled"]["tick"], trade["fee"]) == (2, 7, 10)
    path = folder / "pause.mrc"
    pause = document([*MARKET, "--pause-after", "5", "0", "--save", path])
    assert pause["summary"]["paused"]
    assert pause["summary"]["market"]["trades"][0]["settled"] is None
    full = invoke([*MARKET, "--format", "json"]).stdout
    assert invoke([*MARKET, "--resume", path, "--format", "json"]).stdout == full

    paired = document(EXPLAIN)["comparison"]
    assert paired["metrics"] == document(ECONOMY)["comparison"]["metrics"]
    first = paired["explanation"]["differences"][0]
    assert (first["route"], first["at"]["tick"]) == ("loans", 25500)
    assert [first[arm]["action"]["service"]["accepted"] for arm in ("baseline", "alternative")] == [True, False]
    output = next(m["effect"] for m in paired["metrics"] if m["name"] == "output")
    assert (output["baseline"], output["alternative"], output["standard_error"]) == (4, 0, None)

    many = document([*ECONOMY, "--replicates", "16"])["comparison"]["metrics"]
    assert many == document([*EXPLAIN, "--replicates", "16"])["comparison"]["metrics"]
    output = next(m["effect"] for m in many if m["name"] == "output")
    assert output["pairs"] == 16 and output["difference"] == -3.75
    assert math.isclose(output["standard_error"], 0.25)

    for name in ("LotSizeEffect", "LargerLotsReduceDemand", "FirstBuyLot", "SufficientConditions"):
        args = ["study", STUDY, name]
        whole = document(args)
        if name == "FirstBuyLot":
            assert document([*args, "--steps", "2"])["summary"]["finding"] == "open"
        if name == "SufficientConditions":
            frontier = folder / "frontier"
            part = document([*args, "--branches", "1", "--save", frontier])
            rest = document([*args, "--resume", frontier])
            assert part["summary"]["finding"] == "partial"
            assert part["items"] + rest["items"] == whole["items"]
        print(name, whole["summary"]["finding"])


def failures(folder):
    package = folder / "credit.pkg"
    invoke(["package", CREDIT, package])
    existing = folder / "existing"
    existing.mkdir()
    for args in (["check", CREDIT], ["verify", package], ["inspect", CREDIT, "Credit"],
                 ["run", CREDIT, "Credit", "funds=5", "reserve=1"], ["study", STUDY, "LotSizeEffect"],
                 MARKET, ECONOMY, ["research", CREDIT]):
        result, stream = events([*args, "-o", existing])
        print(args[0], "existing directory", result.returncode, "finished", stream[-1]["success"])
        assert not stream[-1]["success"] and not any(f["event"] == "summary" for f in stream)
        assert result.returncode == 1 and not list(existing.iterdir())
        assert any(json.loads(line).get("code") == "MR-IO001" for line in result.stderr.splitlines())

    invalid = folder / "bad.mr"
    invalid.write_text("module bad; model M {out x: bool = ;}", encoding="utf-8")
    for extra in ([], ["-o", existing]):
        result, stream = events(["check", invalid, *extra])
        assert result.returncode == 1 and not stream[-1]["success"]
        print("invalid source", "with export" if extra else "alone",
              [json.loads(line)["code"] for line in result.stderr.splitlines()])

    for args in (["simulate", STUDY, "--through", "12"], ["simulate", FUNDING[1], "--through", "12"],
                 ["compare", ECONOMY[1], "--against", ECONOMY[3], "--through", "86400"]):
        result = invoke([*args, "--diagnostic-format", "json"], None)
        print(args[0], args[-1], result.returncode, [json.loads(line)["code"] for line in result.stderr.splitlines()])


def timings():
    samples = {key: [] for key in CASES}
    names = list(CASES)
    for i in range(8):
        for name in names[i % len(names):] + names[:i % len(names)]:
            start = time.perf_counter()
            result = invoke(CASES[name])
            elapsed = (time.perf_counter() - start) * 1000
            if i:
                samples[name].append(elapsed)
            if not i:
                print(name, "lines", len(result.stdout.splitlines()))
    for name, values in samples.items():
        print(name, "ms min/median/max", *[round(f(values), 2) for f in (min, statistics.median, max)])


def peak_mib(process: subprocess.Popen[bytes]) -> Optional[float]:
    if os.name != "nt":
        return None

    # PROCESS_MEMORY_COUNTERS begins with two DWORDs followed by eight SIZE_Ts.
    class Counters(ctypes.Structure):
        _fields_ = [
            ("size", ctypes.c_uint32),
            ("faults", ctypes.c_uint32),
            ("sizes", ctypes.c_size_t * 8),
        ]

    data = Counters()
    data.size = ctypes.sizeof(data)

    if not ctypes.windll.psapi.GetProcessMemoryInfo(
        ctypes.c_void_p(int(process._handle)),
        ctypes.byref(data),
        data.size,
    ):
        raise ctypes.WinError()

    return round(data.sizes[0] / (1024 * 1024), 2)


def consume(source, mode, slow):
    flags = ["--format", "jsonl", "--progress", "never"] if mode == "jsonl" else ["-v", "--progress", "always"]
    start = time.perf_counter()
    # Do not let a full diagnostic pipe stall the producer.
    with tempfile.TemporaryFile() as err, tempfile.TemporaryFile() as out:
        with subprocess.Popen([EXE, "study", source, "Run", *flags], stdout=-1, stderr=err) as child:
            while block := child.stdout.read(16384):
                out.write(block)
                if slow:
                    time.sleep(.002)
            assert child.wait(timeout=30) == 0
            elapsed = (time.perf_counter() - start) * 1000
            peak = peak_mib(child)
        size = out.tell()
        out.seek(0)
        digest = hashlib.sha256()
        rows = 0
        for line in out:
            if mode == "jsonl":
                frame = json.loads(line)
                assert frame["v"] == 1
                if frame["event"] == "finished":
                    assert frame["success"]
                    continue
                rows += frame["event"] == "result"
            digest.update(line)
        if mode == "jsonl":
            assert frame["event"] == "finished"
    return elapsed, peak, size, digest.digest(), rows


def backpressure(folder):
    source = folder / "many.mr"
    for count in (1024, 32768):
        source.write_text("module many; model M {in x: int; out y: int=x;} "
                          f"expt Run {{model m: M; domain m.x in 1..={count}; record m.y;}}", encoding="utf-8")
        for mode in ("human", "jsonl"):
            reference = consume(source, mode, False)
            for slow in (False, True):
                runs = [consume(source, mode, slow) for _ in range(3)]
                assert all(row[3] == reference[3] for row in runs)
                if mode == "jsonl":
                    assert all(row[4] == count for row in runs)
                times = [round(row[0], 1) for row in runs]
                print(count, mode, "slow" if slow else "fast", "ms", sorted(times),
                      "peak MiB", [row[1] for row in runs], "bytes", reference[2])


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O so the evidence checks are active.")
    print(platform.platform(), platform.processor(), os.cpu_count(), sys.version.split()[0])
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        walkthrough(root)
        failures(root)
        timings()
        backpressure(root)
