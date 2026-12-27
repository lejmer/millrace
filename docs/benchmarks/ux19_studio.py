"""Studio navigation and local host costs. Run with Tk from the repository root."""
import re
import sys
import time
from pathlib import Path

from ux19 import EXE, peak_mib

sys.path.insert(0, "clients/python")
from workflows import SOURCE, action, display, exercise
from millrace import Connection, PAGE


def navigation(app, _directory):
    app.study.set("SufficientConditions")
    action(app, app.evaluate)
    display(app, "Evidence")
    for _ in range(app.result["case_count"]):
        evidence = app.panel.text.get("1.0", "end-1c")
        labels = re.findall(r"^Case (\d+)\n", evidence, re.MULTILINE)
        print(app.panel.range["text"], "visible case headings", len(labels), labels[:1], labels[-1:],
              "tail", repr(evidence[-115:]))
        if app.panel.next.instate(["disabled"]):
            break
        action(app, app.panel.next.invoke)

    # Map the offscreen window so Tk computes its normal tab order.
    app.root.geometry("1000x700+4000+4000")
    app.root.deiconify()
    app.root.update()
    chain = []
    current = app.root
    for _ in range(100):
        current = current.tk_focusNext()
        if current in chain:
            break
        chain.append(current)
    print("tab stops", len(chain), "editor", app.editor in chain, "report", app.panel.text in chain)


def host(count, width):
    outputs = " ".join(f"out y{i}: int=x;" for i in range(width))
    records = " ".join(f"record m.y{i};" for i in range(width))
    source = (f"module many; model M {{in x: int; {outputs}}} "
              f"expt Run {{model m: M; domain m.x in 1..={count}; {records}}}")
    with Connection(EXE) as client:
        rev = client.build({Path("many.mr"): source})["revision"]
        process = client._transport.process
        page = client.study_page(rev, "Run")
        assert page["case_count"] == count and len(page["cases"]) == PAGE
        peak = peak_mib(process)
        start = time.perf_counter()
        comparison = client.compare_studies(rev, rev, "Run")
        elapsed = (time.perf_counter() - start) * 1000
        assert comparison["changed"] == 0 and comparison["first"] is None
        print(count, width, "peak MiB after page and comparison", peak, peak_mib(process),
              "compare ms", round(elapsed, 1))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O so the evidence checks are active.")
    source = SOURCE.read_text(encoding="utf-8").replace("{ 1, 2 }", "1..=32")
    exercise(navigation, None, source)
    for cases in (1024, 32768):
        for columns in (1, 8):
            host(cases, columns)
