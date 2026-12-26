"""Millrace study editor. Launch from the workspace root with Python 3 and Tk."""

import argparse
import json
from pathlib import Path
import tkinter as tk
from tkinter import filedialog, ttk

from millrace import Connection, HostError, export
from requests_ui import Requests


class Studio:
    def __init__(self, root, client, revision, through):
        self.root = root
        self.client = client
        self.through = through
        self.baseline = self.run = self.timer = None
        self.result = {}
        self.mode = tk.StringVar(value="Declaration")
        self.study = tk.StringVar()
        self.speed = tk.StringVar(value="4")
        self.position = tk.StringVar()
        self.message = tk.StringVar()
        self.jobs = Requests(root, client, self.message)
        root.title("Millrace   /   Study editor")
        root.geometry("1220x790")
        root.minsize(980, 660)
        root.report_callback_exception = self.error
        style = ttk.Style()
        style.theme_use("clam")
        style.configure(".", font=("Segoe UI", 10))
        style.configure("Treeview", rowheight=26)
        style.map("Treeview", background=[("selected", "#195f65")])
        self.title = tk.Label(root, anchor="w", padx=16, pady=10, background="#102b39",
                              foreground="white", font=("Segoe UI", 14, "bold"))
        self.title.pack(fill="x")
        tools = ttk.Frame(root, padding=8)
        tools.pack(fill="x")
        for label, command in [("Run & compare", self.simulate), ("Apply declaration", self.apply),
                               ("Study", self.evaluate), ("Generate source", self.generate),
                               ("Export result", self.save), ("Cancel read", self.cancel)]:
            ttk.Button(tools, text=label, command=command).pack(side="left", padx=3)
        self.names = ttk.Combobox(tools, width=28, textvariable=self.study, state="readonly")
        self.names.pack(side="right")
        body = ttk.Panedwindow(root, orient="horizontal")
        body.pack(fill="both", expand=True, padx=10)
        left, middle, right = [ttk.Frame(body, padding=4) for _ in range(3)]
        for pane, weight in zip((left, middle, right), (1, 3, 2)):
            body.add(pane, weight=weight)
        groups = ttk.Combobox(left, values=["Declaration", "Role"], textvariable=self.mode,
                              state="readonly")
        groups.pack(fill="x", pady=4)
        groups.bind("<<ComboboxSelected>>", lambda _: self.regroup())
        self.tree = ttk.Treeview(left, show="tree", selectmode="browse")
        self.tree.column("#0", width=248)
        self.tree.pack(fill="both", expand=True)
        self.tree.bind("<<TreeviewSelect>>", lambda _: self.select())
        ttk.Label(middle, text="Dependencies     /     select a node to navigate").pack(anchor="w")
        self.canvas = tk.Canvas(middle, width=420, height=235, background="#eef4f3", highlightthickness=0)
        self.canvas.pack(fill="both", expand=True, pady=6)
        self.canvas.bind("<Configure>", lambda _: self.draw())
        self.location = ttk.Label(middle)
        self.location.pack(anchor="w")
        self.editor = tk.Text(middle, width=40, height=8, wrap="word", padx=10, pady=10,
                              font=("Consolas", 11), undo=True)
        self.editor.pack(fill="both", expand=True, pady=6)
        ttk.Label(right, text="Evidence     /     committed record or study").pack(anchor="w")
        self.detail = tk.Text(right, width=43, height=20, wrap="word", padx=10, pady=10,
                              background="#142e3b", foreground="#e1f4ef", font=("Consolas", 10))
        self.detail.pack(fill="both", expand=True, pady=6)
        ttk.Button(right, text="Explain selected record", command=self.explain).pack(fill="x")
        controls = ttk.Frame(root, padding=10)
        controls.pack(fill="x")
        for label, command in [("Play", self.play), ("Stop", self.stop), ("Next", self.next)]:
            ttk.Button(controls, text=label, command=command).pack(side="left", padx=2)
        ttk.Combobox(controls, width=3, state="readonly", values=[1, 4, 16, 60],
                     textvariable=self.speed).pack(side="left", padx=6)
        ttk.Label(controls, text="records/s").pack(side="left")
        self.slider = tk.Scale(controls, from_=0, to=0, showvalue=False, orient="horizontal",
                               command=lambda _: self.seek(self.slider.get(), manual=True))
        self.slider.pack(side="left", fill="x", expand=True, padx=8)
        ttk.Label(controls, width=28, textvariable=self.position).pack(side="right")
        tk.Label(root, textvariable=self.message, anchor="w", padx=14, pady=7, background="#d2e7e2",
                 foreground="#133c43").pack(fill="x")
        self.load(revision)

    def cancel(self):
        self.stop()
        self.jobs.cancel()

    def error(self, kind, error, trace):
        self.stop()
        if not isinstance(error, (HostError, OSError)):
            raise error.with_traceback(trace)
        self.show(error.detail if isinstance(error, HostError) else str(error))
        self.message.set(f"Request failed   /   {error}")

    def load(self, revision, selected=None, graph=None):
        self.stop()
        self.run = None
        self.slider.configure(to=0)
        self.position.set("")
        self.revision = revision
        self.graph = graph if graph is not None else self.client.inspect(revision)
        self.nodes = {e["id"]: e for e in self.graph["elements"]}
        self.title.configure(text=f"Millrace     /     {self.graph['module']}      ·      revision {revision}")
        studies = [n["name"] for n in self.nodes.values() if n["role"] in ("experiment", "query", "hypothesis")]
        self.names["values"] = studies
        if self.study.get() not in studies:
            self.study.set(next(iter(studies), ""))
        self.selected = selected or next(iter(self.nodes), None)
        self.regroup()
        self.show(self.graph["diagnostics"])
        self.message.set(f"{len(self.nodes)} declarations   ·   {len(studies)} studies")

    def regroup(self):
        self.tree.delete(*self.tree.get_children())
        by_role = self.mode.get() == "Role"
        for key, node in self.nodes.items():
            parent = node["role"] if by_role else node["parent"]
            if not self.tree.exists(parent):
                self.tree.insert("", "end", parent, text=parent.split("/")[-1], open=True)
            label = node["name"] if by_role else f"{node['role']}   {node['name']}"
            if self.tree.exists(key):
                self.tree.move(key, parent, "end")
                self.tree.item(key, text=label)
            else:
                self.tree.insert(parent, "end", key, text=label)
        if self.selected:
            self.focus(self.selected)

    def focus(self, key):
        self.tree.selection_set(key)
        self.tree.see(key)
        self.select()

    def select(self):
        selection = self.tree.selection()
        if selection and selection[0] in self.nodes:
            self.selected = selection[0]
            node = self.nodes[self.selected]
            line = node["site"]["range"]["start"]["line"] + 1
            self.location.configure(text=f"{node['role']}    /    {node['name']}    ·    line {line}")
            self.editor.delete("1.0", "end")
            self.editor.insert("1.0", node["text"])
            self.editor.edit_reset()
            self.draw()

    def draw(self):
        canvas = self.canvas
        canvas.delete("all")
        if not self.selected:
            return
        node = self.nodes[self.selected]
        incoming = list(dict.fromkeys(node["dependencies"]))
        outgoing = [k for k, n in self.nodes.items() if self.selected in n["dependencies"]]
        width = max(canvas.winfo_width(), 360)
        height = max(canvas.winfo_height(), 100 + 42 * max(len(incoming), len(outgoing)))
        canvas.configure(scrollregion=(0, 0, width, height))
        canvas.bind("<MouseWheel>", lambda e: canvas.yview_scroll(-int(e.delta / 120), "units"))
        for side, keys in [(1, incoming), (5, outgoing)]:
            for i, key in enumerate(keys):
                x = width * side / 6
                y = height * (i + 1) / (len(keys) + 1)
                edge = 1 if side == 1 else -1
                canvas.create_line(x + edge * width * .15, y, width / 2 - edge * width * .15,
                                   height / 2, fill="#70949b", width=2,
                                   arrow="last" if side == 1 else "first")
                self.box(key, x, y, width)
        self.box(self.selected, width / 2, height / 2, width, True)

    def box(self, key, x, y, width, active=False):
        for item in (self.canvas.create_rectangle(x - width * .15, y - 18, x + width * .15, y + 18,
                                                  fill="#195f65" if active else "white", outline="#9dbabb"),
                     self.canvas.create_text(x, y, text=self.nodes[key]["name"], width=width * .29,
                                             fill="white" if active else "#113744")):
            self.canvas.tag_bind(item, "<Button-1>", lambda _: self.focus(key))

    def apply(self):
        self.stop()
        revision, key = self.revision, self.selected
        source = self.editor.get("1.0", "end-1c")
        old, baseline = self.run, self.baseline

        def edit():
            updated = self.client.edit(revision, key, source)["revision"]
            if old and old is not baseline:
                old.release()
            return updated, self.client.inspect(updated)

        self.jobs.submit(edit, lambda r: self.load(r[0], key, r[1]), read=False)

    def simulate(self):
        self.stop()
        if self.graph["plan"] is None:
            self.message.set("Source-only revision   /   select a named study to evaluate")
            return
        revision, old, baseline = self.revision, self.run, self.baseline

        def execute():
            run = self.client.start(revision)
            run.advance(self.through)
            if old and old is not baseline:
                old.release()
            return run

        def completed(run):
            self.run = run
            self.baseline = baseline or run
            self.slider.configure(to=max(0, run.status["records"] - 1))
            self.jobs.submit(lambda: self.baseline.compare(run), self.compared)

        self.jobs.submit(execute, completed, read=False)

    def compared(self, comparison):
        difference = comparison["first"]
        index = difference["index"] if difference else 0
        result = {"target": self.run.target, "baseline": self.baseline.target,
                  "first": difference, "status": self.run.status}

        def summary():
            self.show(result)
            if difference:
                self.message.set(f"First divergence at record {index}")
            elif comparison["same_summary"]:
                self.message.set("Retained trace and final summary match")
            else:
                self.message.set("Retained trace matches, final summaries differ")

        if self.run.status["records"]:
            self.seek(index, finished=summary)
        else:
            summary()

    def seek(self, index, manual=False, finished=None):
        if not self.run or not self.run.status["records"]:
            return
        index = min(index, self.run.status["records"] - 1)
        if manual and getattr(self, "current", None) == index and getattr(self, "page", None) == (self.run.target, index // 256 * 256):
            return
        if self.jobs.future is not None:
            self.slider.set(getattr(self, "current", 0))
            return
        self.current = index
        if self.slider.get() != index:
            self.slider.set(index)
        start = index // 256 * 256
        target = self.run.target

        def display(records):
            self.records = records
            self.page = (target, start)
            record = records[index - start]
            self.position.set(f"Record {index}    ·    tick {record['at']['tick']}    ·    batch {record['at']['batch']}")
            self.show(record)
            if finished:
                finished()

        if getattr(self, "page", None) == (target, start):
            display(self.records)
        else:
            self.jobs.submit(lambda: self.client.call("trace", target=target, offset=start)["records"], display)

    def next(self):
        self.seek(self.slider.get() + 1)

    def play(self):
        self.stop()
        if self.run and self.slider.get() + 1 < self.run.status["records"]:
            self.next()
            self.timer = self.root.after(1000 // int(self.speed.get()), self.play)

    def stop(self):
        if self.timer is not None:
            self.root.after_cancel(self.timer)
            self.timer = None

    def explain(self):
        self.stop()
        if self.run and self.run.status["records"]:
            run, index = self.run, self.slider.get()
            self.jobs.submit(lambda: run.explain(index), self.show)

    def evaluate(self):
        self.stop()
        if not self.study.get():
            self.message.set("This module contains no named study")
            return
        name, revision, baseline = self.study.get(), self.revision, self.baseline

        def study():
            result = self.client.study(revision, name)
            if baseline and baseline.target["revision"] != revision:
                result["comparison"] = self.client.compare_studies(
                    baseline.target["revision"], revision, name)
            return result

        self.jobs.submit(study, self.show)

    def generate(self):
        self.stop()
        revision, name = self.revision, self.study.get()
        self.jobs.submit(lambda: self.client.call("generate", revision=revision, name=name), self.generated)

    def generated(self, generated):
        window = tk.Toplevel(self.root)
        window.title("Generated study")
        editor = tk.Text(window, undo=True, font=("Consolas", 11))
        editor.insert("1.0", generated["text"])
        editor.pack(fill="both", expand=True)

        base = self.revision

        def publish():
            text = editor.get("1.0", "end-1c")
            runs = {run for run in (self.run, self.baseline) if run}

            def build():
                revision = self.client.build({"generated.mr": text}, base=base)["revision"]
                for run in runs:
                    run.release()
                return revision, self.client.inspect(revision)

            def done(result):
                self.baseline = None
                self.load(result[0], graph=result[1])
                if window.winfo_exists():
                    window.destroy()

            self.jobs.submit(build, done, read=False)

        ttk.Button(window, text="Build as a standalone revision", command=publish).pack()

    def show(self, result):
        self.result = result
        self.detail.configure(state="normal")
        self.detail.delete("1.0", "end")
        # Keep the exported result intact. Bound rendering work on the Tk thread.
        if isinstance(result, dict) and "finding" in result:
            self.detail.insert("end", f"Finding    {result['finding']}\n")
            for issue in result.get("diagnostics", []):
                self.detail.insert("end", f"{issue['level']}    {issue['message']}\n")
        if isinstance(result, dict) and "activation" in result:
            self.detail.insert("end", f"{result['definition']}\n")
            self.detail.insert("end", f"Verified record {result['verified_through']}\n")
            for port in result["layout"]:
                start = port["first"]
                values = result["activation"]["inputs"][start:start + port["width"]]
                self.detail.insert("end", f"{port['name']}    {values}\n")
        remaining = 32768
        parts = []
        for part in json.JSONEncoder(indent=2, ensure_ascii=False).iterencode(result):
            parts.append(part[:remaining])
            remaining -= len(part)
            if remaining <= 0:
                parts.append("\n… Export result for the full record")
                break
        self.detail.insert("end", "".join(parts))
        self.detail.configure(state="disabled")

    def save(self):
        path = filedialog.asksaveasfilename(defaultextension=".json")
        if path:
            export(path, self.result)


def smoke(app):
    app.root.update_idletasks()
    key = next(k for k in app.nodes if k.endswith("/definition/buy_lots"))
    app.focus(key)
    app.mode.set("Role")
    app.regroup()
    app.simulate()
    app.jobs.drain()
    original = app.run.status.copy()
    previous = app.result
    app.jobs.submit(lambda: app.run.explain(8), app.show)
    app.cancel()
    app.jobs.drain()
    assert app.result is previous
    for speed in ("1", "60"):
        app.speed.set(speed)
        app.play()
        app.stop()
        assert app.client.watch(app.run.target)["state"]["version"] == original["version"]
    app.seek(8)
    app.explain()
    app.jobs.drain()
    assert app.result["verified_through"] == 8
    app.editor.delete("1.0", "end")
    app.editor.insert("1.0", app.nodes[key]["text"].replace("if venue_open", "if !venue_open"))
    app.apply()
    app.jobs.drain()
    app.simulate()
    app.jobs.drain()
    assert app.result["first"]["index"] == 7 and app.selected == key
    app.mode.set("Declaration")
    app.regroup()
    app.study.set("LotSizeEffect")
    app.evaluate()
    app.jobs.drain()
    assert app.result["cases"]
    print("Visual authoring, regrouping, playback, divergence and explanation passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default="target/release/millrace")
    parser.add_argument("--source", type=Path)
    jobs = parser.add_mutually_exclusive_group()
    jobs.add_argument("--manifest", type=Path)
    jobs.add_argument("--research", type=Path)
    parser.add_argument("--through", type=int, default=12)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    if not args.source:
        args.source = Path("docs/language/examples/rebalancing.mr")
        if not args.research and not args.manifest:
            args.manifest = Path("examples/markets/fund.json")
    with Connection(args.host) as session:
        job = json.loads(args.manifest.read_bytes()) if args.manifest else None
        built = session.build({args.source: args.source.read_text(encoding="utf-8")}, job)
        if args.research:
            report = session.call("research", revision=built["revision"],
                                  job=json.loads(args.research.read_bytes()))
            if not report.get("source"):
                parser.error(f"No hypothesis generated ({report['status']})")
            built = session.build({"generated.mr": report["source"]}, base=built["revision"])
        root = tk.Tk()
        if args.smoke:
            root.withdraw()
        app = Studio(root, session, built["revision"], args.through)
        if args.smoke:
            if args.research:
                hypothesis = next(n for n in app.nodes.values() if n["role"] == "hypothesis")
                app.focus(hypothesis["id"])
                app.study.set(hypothesis["name"])
                app.evaluate()
                app.jobs.drain()
                assert app.result["finding"]
                print("Generated hypothesis inspection passed")
            else:
                smoke(app)
            root.destroy()
        else:
            root.mainloop()
        app.jobs.close()
