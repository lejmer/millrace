"""Independent acceptance reader for the six records from the research example."""

import json
import operator
import sys
from fractions import Fraction


OPS = {"eq": operator.eq, "lt": operator.lt, "le": operator.le,
       "gt": operator.gt, "ge": operator.ge}


def exact(v):
    if isinstance(v, bool):
        return v
    if isinstance(v, str):
        return int(v)
    return Fraction(int(v["numerator"]), int(v["denominator"]))


def decode(line):
    r = json.loads(line)
    if (r["schema"], r["version"]) != ("millrace.research", 1):
        raise ValueError("unsupported schema or version")
    return r


def prediction(record, case):
    steps = record["derivation"]
    index = 0
    for _ in steps:
        step = steps[index]
        rule = step["rule"]
        if rule == "known":
            return step["value"]
        if rule == "input":
            assert step["operand"]["input"] == record["domain"]["variable"]
            limit = exact(step["offset"]) + exact(step["coefficient"]) * exact(case["parameter"])
            return OPS[step["op"]](exact(case["variable"]), limit)
        if rule == "equivalent":
            index = step["next"]
        elif rule == "select":
            assert step["guard"]["input"] == record["domain"]["guard"]
            index = step["yes" if case["guard"] else "no"]
        else:
            raise ValueError("incomplete or unsupported prediction")
    raise ValueError("invalid proof graph")


def admitted(record, case, mask):
    def term(t):
        return exact(case[t["axis"]] if "axis" in t else t["constant"])

    for r in record["restrictions"]:
        if r["reference"] in record["candidates"]:
            bit = record["candidates"].index(r["reference"])
            if not (mask & (1 << bit)):
                continue
        if term(r["guard"]) and not OPS[r["op"]](term(r["left"]), term(r["right"])):
            return False
    return True


def check_pair(record):
    assert record["claim"] == "model_conditional"
    assert record["regions"] == 28 and len(record["classification"]) == record["subsets"] == 16
    assert {int(s["mask"]) for s in record["supports"]} == {7, 9}
    for support in record["supports"]:
        mask = int(support["mask"])
        assert record["classification"][mask] == "entailed"
        assert admitted(record, support["witness"], mask)
        assert prediction(record, support["witness"])
        assert {d["removed"] for d in support["deletions"]} == {
            i for i in range(len(record["candidates"])) if mask & (1 << i)
        }
        for deletion in support["deletions"]:
            c = deletion["counterexample"]
            assert admitted(record, c, mask ^ (1 << deletion["removed"]))
            assert not admitted(record, c, mask)
            assert not prediction(record, c)

    for decision in record["decisions"]:
        trace = decision["trace"]
        assert trace["version"] == 1
        query = record["query"]
        outputs = {o["root"]: exact(o["value"]) for o in trace["outputs"]}
        actual = OPS[query["op"]](outputs[query["root"]], exact(query["minimum"]))
        assert actual == decision["prediction"] == prediction(record, decision["case"])
        assert outputs["101"] == 4800
        assert any(p["status"] == "violated" and p["role"] == "candidate"
                   for p in decision["premises"])


def main():
    if not __debug__:
        raise RuntimeError("run the acceptance reader with assertions enabled")
    rejected, aborted, opened, partial, warned, normal = map(decode, sys.stdin)
    records = (rejected, aborted, opened, partial, warned, normal)
    assert [r["model_revision"] for r in records] == ["2", "1", "1", "1", "1", "1"]
    assert [r["experiment"] for r in records] == list(map(str, range(1, 7)))
    assert [r["diagnostics"] for r in (rejected, aborted, opened, warned)] == [
        [{"code": code, "outcome": kind}]
        for code, kind in [("MR-C005", "compile_error"), ("MR-R004", "runtime_error"),
                           ("MR-O001", "open_obligation"), ("MR-W001", "warning")]
    ]
    assert rejected["run"] is None and not rejected["plan_created"]
    assert not aborted["published"] and aborted["instance"] == "3"
    for r in (rejected, aborted):
        assert [x["input"] for x in r["assignments"]] == ["2", "3"]
        assert [exact(x["value"]) for x in r["assignments"]] == [Fraction(4, 5), Fraction(1, 2)]
        assert sum(exact(x["value"]) for x in r["assignments"]) == exact(r["left"]) == Fraction(13, 10)
        assert exact(r["right"]) == 1 and r["op"] == "le"
    assert opened["conclusion"] is None
    assert opened["derivation"][0]["reason"] == "step_limit"
    assert opened["derivation"][0]["max_steps"] == 2
    assert any(p["status"] == "unknown" and "left" not in p for p in partial["premises"])
    assert warned["target"]["root"] == "101" and not warned["dependency_path"]
    assert normal["target"]["root"] == "102" and normal["dependency_path"]
    assert not normal["diagnostics"] and normal["decisions"] == warned["decisions"]
    for result in (warned, normal):
        check_pair(result)
    print("Verified four diagnostic outcomes, two supports, five deletions and both decision traces.")


if __name__ == "__main__":
    main()
