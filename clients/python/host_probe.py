"""Measure explanation latency and retained reservations through the real pipe."""
import json
from pathlib import Path
import statistics
import sys
import time

from millrace import Connection


def measure(owner, n):
    path = Path("docs/language/examples/rebalancing.mr")
    files = {path: path.read_text(encoding="utf-8")}
    job = json.loads(Path("examples/markets/fund.json").read_bytes())
    scenario = job["scenario"]
    route = len(scenario["routes"])
    scenario["routes"].append(dict(name="Pulse", source=0, recipient=0,
                                   fields=[], event="Pulse", actions=[]))
    scenario["work_limit"] += 4 * n
    for i in range(1000, 1000 + n):
        scenario["events"].append(dict(route=route, id=i, occurrence=i, revision=1,
                                       at={"tick": 0}, occurred=0, fields=[]))

    owner.build(files, job)
    runs = [owner.start(1), owner.start(1)]
    for run in runs:
        run.advance(1)
    point = runs[1].checkpoint()
    for run in runs:
        run.advance(12)
    assert runs[0].checkpoint()["digest"] == runs[1].checkpoint()["digest"]
    index = n + 8  # First order after the inert deliveries.
    answers = [r.explain(index) for r in runs]
    assert answers[0].pop("replayed_from") == 0
    assert answers[1].pop("replayed_from") == n + 6
    assert answers[0] == answers[1] and answers[0]["activation"]
    samples = [[], []]
    for i in range(51):
        for j in (i % 2, 1 - i % 2):
            start = time.perf_counter_ns()
            runs[j].explain(index)
            samples[j].append((time.perf_counter_ns() - start) / 1e6)
    print("prefix", n, "image bytes", point["bytes"])
    for label, series in zip(("full", "checkpoint"), samples):
        print(label, "median / p95 / max ms", statistics.median(series), sorted(series)[48], max(series))

    print("two runs and three images", owner.call("list")["memory"])
    experiment = next(e for e in owner.inspect(1)["elements"] if e["name"] == "LotSizeEffect")
    for revision in range(1, 5):
        cases = ", ".join(f"0.{i:06}" for i in range(revision, revision + 1024))
        text = experiment["text"].replace("bind fund.return_a = 0.004;", "domain fund.return_a in {" + cases + "};")
        owner.edit(revision, experiment["id"], text)
        if revision > 1:
            owner.compare_studies(revision, revision + 1, "LotSizeEffect")
    assert owner.study(5, "LotSizeEffect")["case_count"] == 1024
    print("plus four edits", owner.call("list")["memory"])
    for run in runs:
        run.release()
    print("after release", owner.call("list")["memory"])


if __name__ == "__main__":
    host = sys.argv[1] if len(sys.argv) > 1 else "target/release/millrace"
    for count in (0, 4096):
        with Connection(host) as session:
            measure(session, count)
