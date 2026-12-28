"""Run from the repository root against a real CLI process."""

from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from millrace import Connection, HostError, export, read_attachments

HOST = sys.argv[1] if len(sys.argv) > 1 else "target/release/millrace"
SOURCE = Path("docs/language/examples/rebalancing.mr")
FUND = Path("examples/markets/fund.json")
FILES = {SOURCE: SOURCE.read_text(encoding="utf-8")}
JOB = json.loads(FUND.read_bytes())


@contextmanager
def rejected(code):
    caught = []
    try:
        yield caught
    except HostError as error:
        assert error.detail["code"] == code, error.detail
        caught.append(error.detail)
    else:
        raise AssertionError(f"Expected {code}")


def permissions(owner, run, branch):
    target = run.target
    with rejected("command"):
        owner.call("grant", target=target)
    participant = owner.grant(target, actor=0)
    researcher = owner.grant(target, actor=None)

    with rejected("denied"):
        researcher.study_page(target["revision"], "Initial", inputs={"quotes": b"private"})

    frame = participant.watch(target)
    assert set(frame["state"]) == {"actor", "accounts", "name", "member_key", "routes", "tick"}
    assert frame["state"]["member_key"] is None
    assert len(frame["state"]["accounts"]) == 1
    assert participant.call("inbox", target=target, route=0, offset=0)["total"]
    with rejected("denied"):
        participant.call("inbox", target=target, route=4, offset=0)
    with rejected("denied"):
        participant.call("columns", target=target, version=run.status["version"], offset=0)
    with rejected("denied"):
        participant.inspect(1)
    with rejected("denied"):
        participant.call("explain", target=target, index=8)
    with rejected("denied"):
        researcher.watch(branch.target)
    with rejected("denied"):
        researcher.call("snapshot", target=dict(target, revision=2))
    with rejected("denied"):
        researcher.call("control", target=target, version=run.status["version"], action=dict(kind="pause"))
    with rejected("cursor"):
        researcher.watch(target, frame)
    with rejected("denied"):
        owner._transport.request(dict(researcher._auth, session=participant.id,
                                      command=dict(op="inspect", revision=1)))
    evidence = researcher.call("explain", target=target, index=8)
    assert evidence["activation"]["outputs"] == [{"Shares": {"asset": 1, "units": 2}}]
    assert len(evidence["layout"]) == 9
    assert len(evidence["catalogue"]) == 6 and len(evidence["referenced_premises"]) == 5
    assert evidence["record"]["market"]["decision"]["Order"]["limit"] == 2500
    position = researcher.watch(target)
    owner.call("revoke", session=researcher.id)
    with rejected("denied"):
        researcher.watch(target, position)
    with rejected("denied"):
        researcher.call("explain", target=target, index=8)


def compare_headless(run):
    result = subprocess.check_output([HOST, "simulate", "--format=json", SOURCE, "--manifest", FUND, "--through", "12"])
    report = json.loads(result)
    assert report["v"] == 1 and report["command"] == "simulate"
    direct = report["summary"]
    records = list(run.records())
    assert [r["market"] for r in records if "market" in r] == [item["market"] for item in report["items"] if "market" in item]
    assert [{k: v for k, v in r.items() if k != "market"} for r in records] == [item["record"] for item in report["items"]]
    state = run.session.watch(run.target)["state"]
    assert [b for page in run.columns() for b in page["balances"]] == direct["balances"]
    for field in ("balances", "state", "pending", "tick", "evidence"):
        assert direct[field] == state[field], field


def simulation(store):
    with Connection(HOST, store=store, lag=8) as owner:
        with rejected("invalid_model") as invalid:
            owner.build({"bad": "module bad; const x: int = ;"})
        assert invalid[0]["diagnostics"][0]["level"] == "compile"
        model = owner.build(FILES, JOB)
        assert model["diagnostics"][0]["level"] == "warning"
        assert owner.study(1, "FirstBuyLot", 2)["diagnostics"][0]["level"] == "open"
        study = owner.study(1, "LotSizeEffect")
        assert study["cases"][0]["baseline"]["outputs"]["buy_lots"] == {"int": 1}
        run = owner.start(1)
        target = run.target
        before = owner.watch(target)
        assert owner.watch(target, before)["idle"]
        with rejected("cursor"):
            owner.watch(target, before)
        frame = owner.watch(target)
        run.control("step", unit="batch", through=12)
        changed = owner.watch(target, frame)
        assert len(changed["records"]) == 6 and not changed["idle"]
        assert run.status["pending"]
        with rejected("stale_command"):
            owner.call("control", target=target, version=0, action=dict(kind="pause"))
        checkpoint = run.checkpoint()
        branch = run.branch(checkpoint["checkpoint"])
        run.control("step", unit="time", through=12)
        with rejected("stale_command"):
            owner.call("columns", target=target, version=changed["state"]["version"], offset=0)
        assert run.status["tick"] == 2 and run.status["records"] == 18
        with rejected("gap"):
            owner.watch(target, changed)
        run.control("resume", through=12, quantum=1)
        assert run.status["running"] == 12
        run.control("pause")
        assert run.status["running"] is None and run.status["pending"]
        saved = owner.call("list")
    with Connection(HOST, store=store) as owner:
        assert owner.call("list") == saved
        run = owner.attach(target)
        branch = owner.attach(branch.target)
        run.advance(12, quantum=2)
        branch.advance(12)
        comparison = run.compare(branch)
        assert comparison["first"] is None and comparison["same_summary"]
        assert run.checkpoint()["digest"] == branch.checkpoint()["digest"]
        assert branch.explain(8)["activation"] == run.explain(8)["activation"]
        assert branch.explain(8)["replayed_from"] == 6
        assert run.explain(8)["replayed_from"] == 6
        compare_headless(run)
        permissions(owner, run, branch)
        elements = owner.inspect(1)["elements"]
        guard = next(e for e in elements if e["id"].endswith("/definition/buy_lots"))
        owner.edit(1, guard["id"], guard["text"].replace("if venue_open", "if !venue_open"))
        with rejected("stale_revision"):
            owner.edit(1, guard["id"], guard["text"])
        assert [e["id"] for e in elements] == [e["id"] for e in owner.inspect(2)["elements"]]
        other = owner.start(2)
        other.advance(12)
        first = run.compare(other)["first"]
        assert first["index"] == 7
        assert first["right"]["outcome"]["Record"]["Shares"]["units"] == 0
        assert run.explain(8)["definition"] == guard["parent"]
        assert owner.call("source", revision=1, file=0)["text"] == FILES[SOURCE]
        invalid_job = json.loads(FUND.read_bytes())
        invalid_job["bindings"][0]["parameters"]["weight_a"]["Ratio"] = dict(numerator=1, denominator=1)
        owner.build(FILES, invalid_job, 2)
        issue = owner.start(3).advance(12)["diagnostics"][0]
        assert issue["level"] == "runtime" and issue["evidence"]["route"] == 5
        count = owner.call("list")["audit"]
        commands = [owner.call("audit", offset=i)["command"]["op"] for i in range(count)]
        assert commands.count("edit") == 1 and commands.count("build") == 2
        assert set(commands) == {"build", "edit", "start", "control", "checkpoint", "branch"}
    with Connection(HOST, store=store) as owner:
        assert owner.call("list")["audit"] == count
        restored = owner.attach(target)
        assert restored.explain(8)["record"] == list(restored.records())[8]


def interventions():
    with Connection(HOST) as owner:
        job = json.loads(Path("examples/dynamics/network.json").read_bytes())
        job["series"] = {
            "arm": "retirement", "period": 1,
            "requests": [{"name": "signals", "source": {"Deliveries": 0}}],
        }
        owner.build({"source": Path("examples/dynamics/funding.mr").read_text(encoding="utf-8")}, job)
        run = owner.start(1)
        with rejected("effective_time"):
            run.control("intervene", after=57300, changes=[{"Disconnect": 30}])
        with rejected("intervention"):
            run.control("intervene", after=57301, changes=[{"Disconnect": 30}])
        run.control("intervene", after=57301, changes=[{"Disconnect": 30}, {"Retire": 20}])
        run.advance(57300)
        assert owner.watch(run.target)["state"]["changes"] == 0
        branch = run.branch(run.checkpoint()["checkpoint"])
        for r in (run, branch):
            r.advance(57304)
            assert owner.watch(r.target)["state"]["changes"] == 2
        diff = run.compare(branch)
        assert diff["same_summary"] and all(e["tick"] == 57301 for e in diff["left"]["changes"])
        rows = list(run.series("signals"))
        assert len(rows) == 5 and rows == list(branch.series("signals"))
        assert rows[0]["value"] == {"Int": 1}


def generation(path):
    with Connection(HOST) as owner:
        owner.build(FILES)
        name = "LargerLotsReduceDemand"
        original = owner.study(1, name)
        generated = owner.call("generate", revision=1, name=name)
        owner.build({"generated": generated["text"]}, base=1)
        rebuilt = owner.study(2, name)
        diff = owner.compare_studies(1, 2, name)
        assert diff["first"] is None and diff["same_exclusions"] and diff["same_evidence"]
        assert original["cases"] == rebuilt["cases"] and original["finding"] == rebuilt["finding"]
        owner.build({"credit": Path("examples/research/credit.mr").read_text(encoding="utf-8")}, base=2)
        report = owner.call("research", revision=3, job=json.loads(Path("examples/research/credit.json").read_bytes()))
        owner.build({"hypotheses": report["source"]}, base=3)
        assert any(e["role"] == "hypothesis" for e in owner.inspect(4)["elements"])
        export(path, report)
        assert json.loads(path.read_bytes()) == report


def recovery(store):
    with Connection(HOST, store=store) as owner:
        owner.build(FILES, JOB)
        start = owner.call("start", revision=1, retry="launch-1")
        run = owner.attach(start["target"])
        run.advance(1)
        prefix = run.checkpoint()
        run.advance(12)
        tail = run.checkpoint()
        original = run.explain(8)
        assert original["replayed_from"] == 6
        assert owner.call("start", revision=1, retry="launch-1") == start
        with rejected("retry_conflict"):
            owner.call("start", revision=2, retry="launch-1")
        before = owner.call("list")
    with Connection(HOST, store=store) as owner:
        assert owner.call("recovery_stats")["covered"] == 2
        assert owner.call("list") == before
        assert owner.call("start", revision=1, retry="launch-1") == start
        assert owner.call("list") == before
        run = owner.attach(start["target"])
        assert run.explain(8) == original
        assert run.checkpoint()["digest"] == tail["digest"]
        reader = owner.grant(run.target, actor=None)
        run.release()
        with rejected("denied"):
            reader.inspect(1)
        with rejected("target"):
            owner.watch(run.target)
        branch = run.branch(prefix["checkpoint"])
        branch.advance(12)
        assert branch.explain(8) == original
        assert branch.checkpoint()["digest"] == tail["digest"]
    damaged = bytearray(store.read_bytes())
    # Last record ends with an embedded image followed by the chain digest.
    damaged[-40] ^= 1
    store.write_bytes(damaged)
    failed = subprocess.run([HOST, "host", "--store", store], input=b"", capture_output=True)
    assert failed.returncode and not failed.stdout


def continuation(store):
    with Connection(HOST, store=store) as owner:
        owner.build(FILES, JOB)
        run = owner.start(1)
        run.control("resume", through=12, quantum=2)
        assert run.status["running"] == 12 and run.status["records"] == 6
        fork = run.branch(run.checkpoint()["checkpoint"])
        # A fresh branch shares the predecessor but has no continuation goal.
        fork.checkpoint()
        fork.advance(12)
        action = dict(kind="continue", quantum=100)
        control = dict(target=run.target, version=1, action=action, retry="finish")
        answer = owner.call("control", **control)
        evidence = run.explain(8)
        assert evidence["replayed_from"] == 6
        assert evidence["activation"] == fork.explain(8)["activation"]
        owner.attach(run.target).checkpoint()
    with Connection(HOST, store=store) as owner:
        assert owner.call("control", **control) == answer
        assert owner.attach(run.target).explain(8) == evidence


def lifetime():
    with Connection(HOST) as owner:
        for i in range(18):
            owner.build(FILES, JOB, base=i)
            run = owner.start(i + 1)
            live = owner.call("list")["memory"]["reserved"]
            run.release()
            assert owner.call("list")["memory"]["reserved"] < live
        assert owner.call("list")["runs"] == []
        assert owner.inspect(1)["module"] == owner.inspect(18)["module"]
        assert owner.start(1).target["run"] == 19


def identities():
    with Connection(HOST) as owner:
        owner.build({"old.mr": "module alpha; const x: int = 1; const other: int = 2;"})
        moved = {"new.mr": "module beta; const y: int = 1;"}
        target = "beta/constant/y"
        old = "alpha/constant/x"
        with rejected("identity"):
            owner.refactor(1, moved, {old: target, "alpha/constant/other": target})
        owner.refactor(1, moved, {old: target})
        owner.edit(2, target, "const y: int = 3;")
        for rev in (1, 2, 3):
            assert owner.inspect(rev)["elements"][0]["identity"] == old


def empirical_study() -> None:
    source = Path("examples/empirical/payoff.mr")
    files = {"quotes": source.parent / "data/prices.csv"}

    with Connection(HOST, locale="sv") as owner, tempfile.TemporaryDirectory() as directory:
        revision = owner.build({source: source.read_text(encoding="utf-8")})["revision"]
        before = owner.call("list")["audit"]

        assert owner.study_sources(revision, "Initial") == {"quotes": "csv"}

        inputs = read_attachments(files, owner.labels["ui-attachment-limit"])
        initial = owner.study(revision, "Initial", inputs=inputs)
        revised = owner.study(revision, "Revised", inputs=inputs)
        path = Path(directory) / "study.json"

        owner.export_study(path, revision, "Initial", inputs=inputs)

        assert initial == json.loads(path.read_bytes())
        assert initial["cases"] != revised["cases"]
        assert initial["context"]["observations"][0]["known_at"] == 11
        assert owner.call("list")["audit"] == before


if __name__ == "__main__":
    empirical_study()
    with tempfile.TemporaryDirectory() as directory:
        simulation(Path(directory) / "study.log")
        interventions()
        recovery(Path(directory) / "recovery.log")
        continuation(Path(directory) / "continuation.log")
        lifetime()
        identities()
        generation(Path(directory) / "report.json")
        comparison = Path(directory) / "comparison.json"
        command = [HOST, "compare", SOURCE, SOURCE, "LotSizeEffect", "--export", comparison]
        subprocess.run(command, check=True)
        assert json.loads(comparison.read_bytes())["comparison"]["first"] is None
        assert subprocess.run(command, capture_output=True).returncode != 0
    print("Host process, replay, permissions, diagnostics, authoring and export passed")
