"""Cross-client acceptance. Run from the repository root with Python 3 and Tk."""
import json
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import tkinter as tk
from unittest.mock import patch

from millrace import DEFAULT_STEPS, PAGE, Connection
from studio import Studio, simulation_clock

HOST = sys.argv[1] if len(sys.argv) > 1 else "target/release/millrace"
SOURCE = Path("docs/language/examples/rebalancing.mr")
FUND = Path("examples/markets/fund.json")
EXPERIMENT = "LotSizeEffect"


def cli(*args):
    data = subprocess.run([HOST, *args, "--format", "json"], check=True, capture_output=True)
    return json.loads(data.stdout)


def action(app, callback):
    callback()
    app.jobs.drain()
    app.root.update()


def display(app, tab="Report"):
    app.panel.view.set(tab)
    app.panel.render()
    return app.panel.text.get("1.0", "end-1c")


def question(app, name, steps=DEFAULT_STEPS):
    app.study.set(name)
    app.choose()
    app.steps = steps
    action(app, app.evaluate)
    report = app.result
    reference = cli("study", SOURCE, name, "--steps", str(steps), "--explain")
    summary = reference["summary"]
    assert report["finding"] == summary["finding"]
    assert report["excluded"] == summary["excluded"]
    assert [d["code"] for d in report["diagnostics"]] == summary["diagnostics"]
    assert report["steps"] == reference["metadata"]["limits"]["steps"]
    for row in reference["items"]:
        if row["kind"] == "case":
            assert report["cases"][row["index"]] == {k: row[k] for k in ("baseline", "treatment")}
        elif row["kind"] == "support":
            for witness in row["witnesses"]:
                assert report["cases"][witness["row"]]["baseline"]["inputs"] == witness["inputs"]
    evidence = report["evidence"] or {}
    if "steps" in evidence:
        assert evidence["steps"] == [item["step"] for item in reference["items"]]
    if "proofs" in evidence:
        assert evidence["proofs"] == [{k: item[k] for k in ("consistency", "removals")}
                                      for item in reference["items"]]
    assert display(app, "Evidence")
    assert display(app, "JSON").startswith("{")
    return display(app)


def source_only(app, directory):
    assert app.graph["plan"] is None
    assert "Open" in question(app, "FirstBuyLot", 2)
    assert app.result["evidence"]["complete"] is False
    assert app.client.compare_studies(1, 1, "FirstBuyLot", 2)["verdict"] == "inconclusive"
    assert cli("compare", SOURCE, SOURCE, "FirstBuyLot", "--steps", "2")["comparison"]["verdict"] == "inconclusive"
    assert "1/480" in question(app, "FirstBuyLot")
    assert "Counterexample" in question(app, "LargerLotsReduceDemand")
    assert "StrongShock" in question(app, "SufficientConditions")
    assert "48.00" in question(app, EXPERIMENT)
    assert app.panel.links
    app.panel.next_location()
    app.panel.activate()
    assert "adjustment_b" in app.editor.get("site.first", "site.last")

    key = next(k for k in app.nodes if k.endswith("/definition/buy_lots"))
    app.focus(key)
    app.editor.delete("1.0", "end")
    app.editor.insert("1.0", "bad declaration")
    app.focus(app.studies[EXPERIMENT])
    app.evaluate()
    assert app.jobs.future is None and app.selected == key
    action(app, app.apply)
    assert app.revision == 1 and app.dirty() and app.panel.kind == "error"
    assert "Unexpected input" in display(app)
    app.revert()
    app.editor.delete("1.0", "end")
    app.editor.insert("1.0", app.nodes[key]["text"].replace("if venue_open", "if !venue_open"))
    action(app, app.apply)
    assert app.revision == 2 and app.base_revision == 1
    assert app.run is None and app.baseline is None
    revised = directory / "revised.mr"
    with patch("studio.filedialog.asksaveasfilename", return_value=str(revised)):
        action(app, app.save_source)
    assert "if !venue_open" in revised.read_text(encoding="utf-8")
    action(app, app.compare_study)
    comparison = app.result["comparison"]
    assert comparison["verdict"] == "different"
    assert "First changed case 1" in display(app)
    assert "Revision 1" in display(app, "Evidence")
    reference = cli("compare", SOURCE, revised, EXPERIMENT)["comparison"]
    # The in-memory revision keeps its original URI. The CLI opens a new path.
    for field in reference:
        if field.endswith("_diagnostics"):
            assert [d["code"] for d in comparison[field]] == [d["code"] for d in reference[field]]
        else:
            assert comparison[field] == reference[field], field
    action(app, app.pin)
    assert app.base_revision == 2 and app.buttons["Compare study"].instate(["disabled"])


def pages(app, directory):
    app.study.set("SufficientConditions")
    action(app, app.evaluate)
    assert app.result["case_count"] > PAGE and len(app.result["cases"]) == PAGE
    action(app, app.panel.next.invoke)
    assert app.result["offset"] == PAGE and "context" in app.result
    assert app.panel.next.instate(["disabled"])
    report = directory / "all.json"
    with patch("studio.filedialog.asksaveasfilename", return_value=str(report)):
        action(app, app.save)
    full = app.client.study(app.revision, app.study.get())
    assert json.loads(report.read_bytes()) == full
    action(app, app.panel.previous.invoke)
    assert app.result["offset"] == 0
    display(app, "Evidence")
    windows = []
    while True:
        text = app.panel.text.get("1.0", "end-1c")
        assert len(text) <= 32768
        windows.append(text)
        if app.panel.next.instate(["disabled"]):
            break
        action(app, app.panel.next.invoke)
    headings = re.findall(r"^Case (\d+)$", "".join(windows), re.MULTILINE)
    assert list(map(int, headings)) == list(range(1, full["case_count"] + 1))
    for window in reversed(windows[:-1]):
        action(app, app.panel.previous.invoke)
        assert app.panel.text.get("1.0", "end-1c") == window
    assert app.panel.previous.instate(["disabled"])
    large = {"message": "Ω" * 80000}
    app.show(large, "error")
    raw = display(app, "JSON")
    while not app.panel.next.instate(["disabled"]):
        app.panel.next.invoke()
        raw += app.panel.text.get("1.0", "end-1c")
    assert json.loads(raw) == large
    try:
        app.client.export_study(report, app.revision, EXPERIMENT)
    except FileExistsError:
        pass
    else:
        raise AssertionError("Replaced a prior result")
    assert json.loads(report.read_bytes()) == full


def simulation(app, _directory):
    action(app, app.simulate)
    assert "Baseline recorded" in display(app)
    assert "Trades" in display(app, "Evidence")
    reference = cli("simulate", SOURCE, "--manifest", FUND, "--through", "12")
    assert list(app.run.records()) == [
        dict(row["record"], **({"market": row["market"]} if "market" in row else {}))
        for row in reference["items"]
    ]
    app.seek(8)
    action(app, app.explain)
    assert "buy_shares" in display(app) and "venue_open" in display(app, "Evidence")
    python = subprocess.check_output([sys.executable, "-B", "clients/python/millrace.py", SOURCE,
                                      "--host", HOST, "--manifest", FUND, "--through", "12", "--explain", "8"])
    assert json.loads(python)["left"]["explanation"] == app.result


def localized():
    with Connection(HOST, locale="sv") as client:
        rev = client.build({SOURCE: SOURCE.read_text(encoding="utf-8")}, json.loads(FUND.read_bytes()))["revision"]
        root = tk.Tk()
        root.withdraw()
        app = Studio(root, client, rev, 12, name=EXPERIMENT)
        try:
            assert app.buttons["Run study"]["text"] == "Kör studie"
            action(app, app.evaluate)
            report = display(app)
            assert "Registrerade utfall" in report and "48.00" in report and "buy_shares" in report
            assert json.loads(display(app, "JSON")) == app.result
            action(app, app.simulate)
            action(app, lambda: app.seek(8))
            assert "2500 lagringsenheter" in display(app)
            action(app, app.explain)
            assert "venue_open" in display(app, "Evidence")
        finally:
            app.jobs.close()
            root.destroy()
    print("localized passed")


def clocks():
    for name in ("sectors", "funding"):
        path = Path(f"examples/dynamics/{name}.mr")
        with Connection(HOST, locale="en") as client:
            rev = client.build({path: path.read_text(encoding="utf-8")},
                               json.loads(path.with_suffix(".json").read_bytes()))["revision"]
            graph = client.inspect(rev)
            plan = graph["plan"]
            if name == "funding":
                assert simulation_clock(plan, 57720) == 57720
                for invalid in (None, 12, (1 << 62) + 1):
                    try:
                        simulation_clock(plan, invalid)
                    except ValueError as error:
                        assert "57300" in str(error)
                    else:
                        raise AssertionError(invalid)
            else:
                assert simulation_clock(plan, None) == 86399
                assert simulation_clock(plan, 86400) == 86400
            root = tk.Tk()
            root.withdraw()
            app = Studio(root, client, rev, None if name == "sectors" else plan["start"], graph=graph)
            try:
                assert str(app.through) in display(app)
                action(app, app.simulate)
                assert app.run.status["tick"] == app.through
                if name == "sectors":
                    assert "disabled" in display(app) and "Select a record" not in display(app)
                    assert app.buttons["Explain record"].instate(["disabled"])
            finally:
                app.jobs.close()
                root.destroy()
    assert simulation_clock({"start": 32400000000, "hz": 1000000}, 32400000001) == 32400000001
    print("clocks passed")


def exercise(test, directory, source, manifest=None):
    with Connection(HOST, locale="en") as client:
        rev = client.build({SOURCE: source}, manifest)["revision"]
        root = tk.Tk()
        root.withdraw()
        app = Studio(root, client, rev, 12, name=EXPERIMENT)
        try:
            test(app, directory)
        finally:
            app.jobs.close()
            root.destroy()
    print(test.__name__, "passed")


if __name__ == "__main__":
    clocks()
    localized()
    text = SOURCE.read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory() as folder:
        exercise(source_only, Path(folder), text)
        exercise(pages, Path(folder), text.replace("{ 1, 2 }", "1..=32"))
        exercise(simulation, Path(folder), text, json.loads(FUND.read_bytes()))
