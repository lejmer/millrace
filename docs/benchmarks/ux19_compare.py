"""Cross-build evidence and scaling. Pass baseline and candidate executable paths."""
import argparse
from pathlib import Path
import statistics
import sys
import time

sys.path.insert(0, "clients/python")
from millrace import Connection
from ux19 import peak_mib

SOURCE = Path("docs/language/examples/rebalancing.mr")


def many(count, width=1):
    outputs = " ".join(f"out y{i}: int=x;" for i in range(width))
    records = " ".join(f"record m.y{i};" for i in range(width))
    return (f"module many; model M {{in x: int; {outputs}}} "
            f"expt Run {{model m: M; domain m.x in 1..={count}; {records}}}")


def comparisons(executable):
    source = SOURCE.read_text(encoding="utf-8")
    cases = [
        ("SufficientConditions", "{ 1, 2 }", "1..=32"),
        ("SufficientConditions", ">= 1 / 480", ">= 1 / 440"),
        ("SufficientConditions", ">= 1 / 240", ">= 1 / 480"),
        ("LotSizeEffect", "", ""),
        ("LotSizeEffect", "treatment = 2", "treatment = 1"),
        ("SufficientConditions", "lot_size == 1", "lot_size == 2"),
        ("FirstBuyLot", "target fund.buy_lots >= 1", "target fund.buy_lots >= 2"),
        ("LargerLotsReduceDemand", "", ""),
        ("FirstBuyLot", "", ""),
    ]
    with Connection(executable) as client:
        base = last = client.build({SOURCE: source})["revision"]
        for name, old, new in cases:
            assert old in source
            last = client.build({SOURCE: source.replace(old, new)}, base=last)["revision"]
            for steps in ([2, 1024] if name == "FirstBuyLot" else [1024]):
                result = client.compare_studies(base, last, name, steps)
                if old == "lot_size == 1":
                    assert result["changed"] == 0 and not result["same_evidence"]
                    assert result["verdict"] == "different"
                yield result
        for upper in (257, 256, 255, 1):
            left = client.build({"many.mr": many(257)}, base=last)["revision"]
            last = client.build({"many.mr": many(upper)}, base=left)["revision"]
            result = client.compare_studies(left, last, "Run")
            assert result["changed"] == 257 - upper
            if upper < 257:
                assert result["first"]["index"] == upper and result["first"]["right"] is None
            yield result


def measure(executable, count, width):
    with Connection(executable) as client:
        revision = client.build({"many.mr": many(count, width)})["revision"]
        assert client.study_page(revision, "Run")["case_count"] == count
        start = time.perf_counter()
        result = client.compare_studies(revision, revision, "Run")
        elapsed = (time.perf_counter() - start) * 1000
        assert result["verdict"] == "identical"
        return elapsed, peak_mib(client._transport.process)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O so the evidence checks are active.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline")
    parser.add_argument("candidate")
    args = parser.parse_args()
    binaries = [args.baseline, args.candidate]
    baseline, candidate = [list(comparisons(exe)) for exe in binaries]
    assert baseline == candidate
    print(len(baseline), "matching comparisons")
    for count in (1024, 32768):
        for width in (1, 8):
            runs = [[], []]
            for i in range(6):
                for index in (i % 2, 1 - i % 2):
                    sample = measure(binaries[index], count, width)
                    if i:
                        runs[index].append(sample)
            for binary, samples in zip(binaries, runs):
                elapsed, peak = zip(*samples)
                print(binary, count, width, "median ms", round(statistics.median(elapsed), 1),
                      "range ms", (round(min(elapsed), 1), round(max(elapsed), 1)),
                      "max MiB", max(peak) if peak[0] is not None else "unavailable")
