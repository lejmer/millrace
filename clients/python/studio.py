"""Millrace study editor. Launch from the workspace root with Python 3 and Tk."""

import argparse
import json
from pathlib import Path
import tkinter as tk
from tkinter import filedialog, ttk
from typing import Optional

from millrace import (
    DEFAULT_STEPS,
    PAGE,
    Connection,
    HostError,
    export,
    read_attachments,
    report_failure,
    write_new,
)
from studio_report import ReportPane
from requests_ui import Requests


def simulation_clock(plan, requested):
    if plan is None:
        return None
    through = requested if requested is not None else plan.get("first_period_end")
    start = plan["start"]
    if through is None or not start <= through <= 1 << 62:
        raise ValueError(f"Use --through with an inclusive tick between {start} and {1 << 62} "
                         f"({plan['hz']} Hz).")
    return through


ACTIONS = {
    "Apply edit": "studio-apply", "Revert edit": "studio-revert", "Save source…": "studio-save",
    "Set baseline": "studio-pin", "Export result…": "studio-export", "Cancel read": "studio-cancel",
    "Inspect inputs": "ui-observation-plan",
    "Run study": "studio-run", "Compare study": "studio-compare", "Generate source": "studio-generate",
}


class Studio:
    def __init__(self, root, client, revision, through, *, steps=DEFAULT_STEPS, name=None, baseline=None, graph=None):
        self.steps = steps
        self.base_revision = baseline or revision
        self.buttons = {}
        self.root = root
        self.client = client
        self.labels = t = client.labels
        self.through = through
        self.baseline = self.run = self.timer = None
        self.result = {}
        self.inputs: dict[str, bytes] = {}
        self.mode = tk.StringVar(value="Declaration")
        self.study = tk.StringVar(value=name or "")
        self.speed = tk.StringVar(value="4")
        self.position = tk.StringVar()
        self.message = tk.StringVar()
        self.jobs = Requests(root, client, self.message, self.busy)
        root.title("Millrace   /   Study editor")
        root.geometry("1280x820")
        root.minsize(1030, 670)
        root.report_callback_exception = self.error
        style = ttk.Style()
        style.theme_use("clam")
        paper = "#eef3f5"
        root.configure(background=paper)
        style.configure(".", font=("Segoe UI", 10), background=paper, foreground="#183747")
        style.configure("TButton", background="#ffffff", padding=(9, 5), borderwidth=0)
        style.map("TButton", background=[("disabled", "#e4ecee"), ("active", "#cde8e5")],
                  foreground=[("disabled", "#687c88")])
        style.configure("Primary.TButton", background="#156660", foreground="#ffffff")
        style.map("Primary.TButton", background=[("disabled", "#e4ecee"), ("active", "#12524e")])
        style.configure("Toolbutton", padding=(10, 4), borderwidth=0)
        style.map("Toolbutton", background=[("selected", "#143a4b"), ("active", "#cde8e5")],
                  foreground=[("selected", "#ffffff")])
        style.configure("TLabel", foreground="#365666")
        style.configure("TCombobox", padding=4, arrowsize=14)
        style.map("TCombobox", fieldbackground=[("readonly", "white")])
        style.configure("Treeview", background="#ffffff", fieldbackground="#ffffff", borderwidth=0)
        style.configure("Treeview", rowheight=26)
        style.map("Treeview", background=[("selected", "#195f65")])
        self.title = tk.Label(root, anchor="w", padx=16, pady=10, background="#102b39",
                              foreground="white", font=("Segoe UI", 14, "bold"))
        self.title.pack(fill="x")

        def toolbar(actions):
            row = ttk.Frame(root, padding=(10, 4))
            row.pack(fill="x")
            for label, action in actions:
                button = ttk.Button(row, text=t[ACTIONS[label]], command=action)
                button.pack(side="left", padx=2)
                self.buttons[label] = button
            return row

        tools = toolbar([("Apply edit", self.apply), ("Revert edit", self.revert),
                         ("Save source…", self.save_source), ("Set baseline", self.pin),
                         ("Export result…", self.save), ("Cancel read", self.cancel)])
        self.baseline_label = ttk.Label(tools)
        self.baseline_label.pack(side="right", padx=8)

        questions = toolbar([("Inspect inputs", self.inspect_inputs), ("Run study", self.evaluate), ("Compare study", self.compare_study),
                             ("Generate source", self.generate)])
        self.names = ttk.Combobox(questions, width=28, textvariable=self.study, state="readonly")
        self.names.pack(side="left", padx=5, before=self.buttons["Run study"])
        self.names.bind("<<ComboboxSelected>>", self.choose)
        self.buttons["Simulate"] = ttk.Button(questions, text=t["studio-through"], command=self.simulate)
        self.buttons["Simulate"].pack(side="right", padx=3)
        for label in ("Apply edit", "Run study", "Simulate"):
            self.buttons[label].configure(style="Primary.TButton")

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
        ttk.Label(middle, text=t["studio-dependencies"]).pack(anchor="w")
        self.canvas = tk.Canvas(middle, width=420, height=235, background="#eef4f3", highlightthickness=0)
        self.canvas.pack(fill="both", expand=True, pady=6)
        self.boxes = {}
        self.canvas.bind("<MouseWheel>", lambda e: self.canvas.yview_scroll(-int(e.delta / 120), "units"))
        self.canvas.bind("<Button-1>", self.pick_node)
        self.canvas.bind("<Configure>", lambda _: self.draw())
        self.location = ttk.Label(middle)
        self.location.pack(anchor="w")
        self.editor = tk.Text(middle, width=40, height=8, wrap="word", padx=10, pady=10, relief="flat",
                              font=("Consolas", 11), undo=True)
        self.editor.pack(fill="both", expand=True, pady=6)
        self.editor.tag_configure("site", background="#ffe4a8", foreground="#142e3b")
        self.buttons["Explain record"] = ttk.Button(right, text=t["studio-explain"], command=self.explain)
        self.buttons["Explain record"].pack(side="bottom", fill="x")
        self.panel = ReportPane(right, self.request_page, self.navigate, t)
        self.panel.pack(fill="both", expand=True)
        self.editor.bind("<Escape>", lambda _: self.panel.text.focus_set())
        controls = ttk.Frame(root, padding=10)
        controls.pack(fill="x")
        for label, command in [("Play", self.play), ("Stop", self.stop), ("Next", self.next)]:
            ttk.Button(controls, text=t["studio-" + label.lower()], command=command).pack(side="left", padx=2)
        ttk.Combobox(controls, width=3, state="readonly", values=[1, 4, 16, 60],
                     textvariable=self.speed).pack(side="left", padx=6)
        ttk.Label(controls, text="records/s").pack(side="left")
        self.slider = tk.Scale(controls, from_=0, to=0, showvalue=False, orient="horizontal",
                               command=lambda _: self.seek(self.slider.get(), manual=True))
        self.slider.pack(side="left", fill="x", expand=True, padx=8)
        ttk.Label(controls, width=28, textvariable=self.position).pack(side="right")
        tk.Label(root, textvariable=self.message, anchor="w", padx=14, pady=7, background="#d2e7e2",
                 foreground="#133c43").pack(fill="x")
        self.selected = None
        self.load(revision, graph=graph)

    def busy(self, active, read=False):
        for label, button in self.buttons.items():
            enabled = not active
            if label == "Cancel read":
                enabled = active and read
            elif label in ("Inspect inputs", "Run study", "Generate source", "Compare study"):
                enabled &= bool(self.study.get())
                if label == "Compare study":
                    enabled &= self.base_revision != self.revision
            elif label == "Simulate":
                enabled &= self.graph["plan"] is not None
            elif label == "Set baseline":
                enabled &= self.base_revision != self.revision
            elif label == "Explain record":
                enabled &= bool(self.run and self.run.status["records"])
            elif label in ("Apply edit", "Revert edit"):
                enabled &= bool(self.selected)
            elif label == "Export result…":
                enabled &= self.panel.kind != "ready"
            button.configure(state="normal" if enabled else "disabled")
        self.names.configure(state="disabled" if active else "readonly")
        self.editor.configure(state="disabled" if active else "normal")

    def dirty(self):
        return self.selected and self.editor.get("1.0", "end-1c") != self.nodes[self.selected]["text"]

    def ready(self):
        self.stop()
        if self.dirty():
            self.message.set(self.labels["studio-draft"])
            return False
        return self.jobs.future is None

    def choose(self, event=None):
        if self.study.get() and self.ready():
            self.focus(self.studies[self.study.get()])

    def revert(self):
        if self.selected:
            self.open_node(self.selected)
            self.message.set("Draft reverted")

    def pin(self):
        if not self.ready():
            return

        def done(_):
            self.base_revision = self.revision
            self.baseline = self.run
            self.baseline_label.configure(text=f"{self.labels['ui-baseline']}   ·   {self.labels['ui-revision']} {self.base_revision}")
            self.welcome()
            self.message.set("Baseline updated. Apply another edit to compare.")

        if self.baseline and self.baseline is not self.run:
            self.jobs.submit(self.baseline.release, done, read=False, phase="Releasing earlier run")
        else:
            done(None)


    def cancel(self):
        self.stop()
        self.jobs.cancel()

    def error(self, kind, error, trace):
        self.stop()
        if not isinstance(error, (HostError, OSError, ConnectionError, ValueError)):
            raise error.with_traceback(trace)
        if isinstance(error, FileExistsError):
            self.message.set("Choose a new destination. The existing file is unchanged.")
            return
        self.show(error.detail if isinstance(error, HostError) else {"message": str(error)}, "error")
        self.message.set(f"Request failed   /   {error}")

    def load(self, revision, selected=None, graph=None):
        self.stop()
        self.run = None
        self.slider.configure(to=0)
        self.position.set("")
        self.revision = revision
        self.graph = graph if graph is not None else self.client.inspect(revision)
        plan = self.graph["plan"]
        self.panel.plan = plan
        self.through = simulation_clock(plan, self.through)
        if plan:
            self.buttons["Simulate"].configure(text=f"{self.labels['studio-through']} {self.through}")
        self.nodes = {e["id"]: e for e in self.graph["elements"]}
        self.dependents = {}
        for key, node in self.nodes.items():
            for dependency in dict.fromkeys(node["dependencies"]):
                self.dependents.setdefault(dependency, []).append(key)
        self.panel.sources = {(s["file"], s["uri"], s["version"]) for s in self.graph["files"]}
        self.title.configure(text=f"Millrace     /     {self.graph['module']}      ·      revision {revision}")
        self.studies = {n["name"]: key for key, n in self.nodes.items()
                        if n["role"] in ("experiment", "query", "hypothesis") and n["site"]["file"] == 0}
        self.names["values"] = list(self.studies)
        if self.study.get() not in self.studies:
            self.study.set(next(iter(self.studies), ""))
        self.baseline_label.configure(text=f"{self.labels['ui-baseline']}   ·   {self.labels['ui-revision']} {self.base_revision}")
        self.selected = None
        self.current = 0
        self.page = None
        self.records = []
        self.slider.set(0)
        self.regroup()
        key = selected or self.studies.get(self.study.get()) or next(iter(self.nodes), None)
        if key in self.nodes:
            self.focus(key)
        self.welcome()
        self.message.set(f"{len(self.nodes)} declarations   ·   {len(self.studies)} studies")

    def welcome(self):
        self.show({"revision": self.revision, "module": self.graph["module"],
                   "diagnostics": self.graph["diagnostics"], "studies": list(self.studies),
                   "simulation": self.graph["plan"], "through": self.through}, "ready")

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
        if not selection or selection[0] not in self.nodes or selection[0] == self.selected:
            return
        if self.dirty() or self.jobs.future is not None:
            if self.selected:
                self.tree.selection_set(self.selected)
            self.message.set("Apply or revert the draft first." if self.dirty() else "Request in progress")
            return
        self.open_node(selection[0])

    def open_node(self, key):
        self.selected = key
        node = self.nodes[key]
        if self.studies.get(node["name"]) == key:
            self.study.set(node["name"])
        line = node["site"]["range"]["start"]["line"] + 1
        self.location.configure(text=f"{node['role']}    /    {node['name']}    ·    line {line}")
        self.editor.delete("1.0", "end")
        self.editor.insert("1.0", node["text"])
        self.editor.edit_reset()
        self.draw()

    def navigate(self, site):
        if not self.ready():
            return
        start, end = site["bytes"]
        enclosing = []
        for key, node in self.nodes.items():
            span = node["site"]
            a, b = span["bytes"]
            if (span["file"], span["version"], span["uri"]) == (site["file"], site["version"], site["uri"]):
                if a <= start <= end <= b:
                    enclosing.append((b - a, key, a))
        if not enclosing:
            self.message.set("The diagnostic is outside an editable declaration.")
            return
        _, key, base = min(enclosing)
        self.focus(key)
        source = self.nodes[key]["text"].encode("utf-8")
        first, last = (f"1.0 + {len(source[:pos-base].decode('utf-8'))} chars" for pos in (start, end))
        self.editor.tag_remove("site", "1.0", "end")
        self.editor.tag_add("site", first, last)
        self.editor.see(first)
        self.editor.focus_set()

    def pick_node(self, event):
        for item in self.canvas.find_withtag("current"):
            if item in self.boxes:
                self.focus(self.boxes[item])

    def draw(self):
        self.boxes.clear()
        canvas = self.canvas
        canvas.delete("all")
        if not self.selected:
            return
        node = self.nodes[self.selected]
        incoming = list(dict.fromkeys(node["dependencies"]))
        outgoing = self.dependents.get(self.selected, ())
        width = max(canvas.winfo_width(), 360)
        height = max(canvas.winfo_height(), 100 + 42 * max(len(incoming), len(outgoing)))
        canvas.configure(scrollregion=(0, 0, width, height))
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
            self.boxes[item] = key

    def apply(self):
        self.stop()
        if not self.dirty():
            self.message.set("No unapplied changes")
            return
        revision, key = self.revision, self.selected
        source = self.editor.get("1.0", "end-1c")
        old, baseline = self.run, self.baseline

        def edit():
            updated = self.client.edit(revision, key, source)["revision"]
            if old and old is not baseline:
                old.release()
            return updated, self.client.inspect(updated)

        self.jobs.submit(edit, lambda r: self.load(r[0], key, r[1]), read=False, phase="Checking edit")

    def simulate(self):
        if not self.ready() or self.graph["plan"] is None:
            return
        revision, old, baseline = self.revision, self.run, self.baseline
        base = self.base_revision

        def execute():
            created = []

            def advance(rev):
                run = self.client.start(rev)
                created.append(run)
                run.advance(self.through)
                return run

            try:
                original = baseline or advance(base)
                run = original if base == revision else advance(revision)
                if old and old is not baseline:
                    old.release()
                return original, run
            except Exception:
                for run in created:
                    run.release()
                raise

        def completed(pair):
            self.baseline, self.run = pair
            self.slider.configure(to=max(0, self.run.status["records"] - 1))
            self.jobs.submit(lambda: pair[0].compare(pair[1]), self.compared, phase="Comparing retained records")

        self.jobs.submit(execute, completed, read=False, phase=f"Simulating through tick {self.through}")

    def compared(self, comparison):
        difference = comparison["first"]
        index = difference["index"] if difference else 0
        result = {**comparison, "target": self.run.target, "baseline": self.baseline.target,
                  "status": self.run.status, "trace_enabled": self.graph["plan"]["trace"]}

        def summary():
            self.show(result, "simulation")
            if not self.run.status["records"]:
                self.message.set(self.labels["studio-quiet"] if result["trace_enabled"]
                                 else self.labels["ui-no-trace"])
            elif self.run is self.baseline:
                self.message.set(self.labels["studio-baseline"])
            elif difference:
                self.message.set(f"First divergence at record {index}")
            elif comparison["same_summary"]:
                self.message.set(self.labels["studio-match-trace"])
            else:
                self.message.set(self.labels["studio-differ-trace"])

        if self.run.status["records"]:
            self.seek(index, finished=summary)
        else:
            summary()

    def seek(self, index, manual=False, finished=None):
        if not self.run or not self.run.status["records"]:
            return
        index = min(index, self.run.status["records"] - 1)
        if manual and getattr(self, "current", None) == index and getattr(self, "page", None) == (self.run.target, index // PAGE * PAGE):
            return
        if self.jobs.future is not None:
            self.slider.set(getattr(self, "current", 0))
            return
        self.current = index
        if self.slider.get() != index:
            self.slider.set(index)
        start = index // PAGE * PAGE
        target = self.run.target

        def display(records):
            self.records = records
            self.page = (target, start)
            record = records[index - start]
            self.position.set(f"Record {index}    ·    tick {record['at']['tick']}    ·    batch {record['at']['batch']}")
            self.show(record, "record", index=index)
            if finished:
                finished()

        if getattr(self, "page", None) == (target, start):
            display(self.records)
        else:
            self.jobs.submit(lambda: self.client.call("trace", target=target, offset=start)["records"], display, phase="Reading trace")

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
        if self.ready() and self.run and self.run.status["records"]:
            run, index = self.run, self.slider.get()
            self.jobs.submit(lambda: run.explain(index), lambda r: self.show(r, "explain"),
                             phase=f"Replaying record #{index}")

    def request_page(self, offset: int) -> None:
        if self.panel.kind == "study_plan":
            self.inspect_inputs(offset)
        else:
            self.study_page(offset)

    def inspect_inputs(self, offset: Optional[int] = None) -> None:
        if not self.ready() or not self.study.get():
            return

        name = self.study.get() if offset is None else self.result["name"]
        revision = self.revision

        self.jobs.submit(
            lambda: self.client.study_plan(revision, name, offset or 0),
            lambda page: self.show(page, "study_plan", keep_view=offset is not None),
            phase=self.labels["ui-observation-plan"],
        )

    def evaluate(self) -> None:
        if not self.ready() or not self.study.get():
            return

        revision, name = self.revision, self.study.get()

        def choose(sources: dict[str, str]) -> None:
            if self.revision != revision or self.study.get() != name:
                return

            files: dict[str, Path] = {}

            for source, provider in sources.items():
                path = filedialog.askopenfilename(
                    title=f"{self.labels['ui-choose-observations']} · {source}",
                    filetypes=[(provider.upper(), f"*.{provider}")],
                )

                if not path:
                    return

                files[source] = Path(path)

            self.study_page(0, name, files)

        self.jobs.submit(
            lambda: self.client.study_sources(revision, name),
            choose,
            phase=self.labels["ui-observation-plan"],
        )

    def study_page(
        self,
        offset: int,
        name: Optional[str] = None,
        files: Optional[dict[str, Path]] = None,
    ) -> None:
        if not self.ready():
            return

        paging = name is None
        name = name or self.result["name"]
        revision, steps = self.revision, self.steps
        context = self.result.get("context") if paging else None
        retained = self.inputs if paging else {}

        def run() -> tuple[dict, dict[str, bytes]]:
            inputs = read_attachments(files, self.labels["ui-attachment-limit"]) if files else retained
            page = self.client.study_page(revision, name, steps, offset, inputs=inputs)

            return page, inputs

        def done(result: tuple[dict, dict[str, bytes]]) -> None:
            page, inputs = result

            if context is not None:
                page["context"] = context

            self.show(page, "study", keep_view=paging)
            self.inputs = inputs
            self.message.set(f"{self.labels['ui-revision']} {revision}   ·   {steps} {self.labels['studio-allowed']}")

        self.jobs.submit(run, done, phase=f"Evaluating {name}")

    def compare_study(self):
        if not self.ready() or not self.study.get() or self.revision == self.base_revision:
            return
        name, left, right, steps = self.study.get(), self.base_revision, self.revision, self.steps

        def compare():
            comparison = self.client.compare_studies(left, right, name, steps)
            return dict(v=1, name=name, left=left, right=right, steps=steps, comparison=comparison)

        self.jobs.submit(compare, lambda r: self.show(r, "comparison"), phase=f"Comparing {name}")

    def generate(self):
        if not self.ready() or not self.study.get():
            return
        revision, name = self.revision, self.study.get()
        self.jobs.submit(lambda: self.client.call("generate", revision=revision, name=name), self.generated,
                         phase="Generating standalone source")

    def generated(self, generated):
        window = tk.Toplevel(self.root)
        window.title("Generated study")
        editor = tk.Text(window, undo=True, font=("Consolas", 11))
        editor.insert("1.0", generated["text"])
        editor.pack(fill="both", expand=True)

        base = self.revision

        def publish():
            if not self.ready() or self.revision != base:
                self.message.set("The revision changed. Generate source again before building.")
                return
            text = editor.get("1.0", "end-1c")
            runs = {run for run in (self.run, self.baseline) if run}

            def build():
                revision = self.client.build({"generated.mr": text}, base=base)["revision"]
                for run in runs:
                    run.release()
                return revision, self.client.inspect(revision)

            def done(result):
                self.baseline = None
                self.base_revision = result[0]
                self.load(result[0], graph=result[1])
                if window.winfo_exists():
                    window.destroy()

            self.jobs.submit(build, done, read=False, phase="Checking generated source")

        ttk.Button(window, text="Build as a standalone revision", command=publish).pack()

    def show(self, result, kind="explain", **options):
        self.inputs = {}
        self.result = result
        self.panel.show(result, kind, **options)
        self.busy(False)

    def save_source(self):
        if not self.ready():
            return
        path = filedialog.asksaveasfilename(confirmoverwrite=False, title="Save revision to a new file", defaultextension=".mr")
        if path:
            revision = self.revision

            def write():
                source = self.client.call("source", revision=revision, file=0)
                write_new(path, lambda f: f.write(source["text"]))

            self.jobs.submit(write, lambda _: self.message.set(f"Saved revision {revision} to {path}"),
                             read=False, phase="Saving source")

    def save(self):
        if not self.ready():
            return
        path = filedialog.asksaveasfilename(confirmoverwrite=False, title="Export to a new file", defaultextension=".json")
        if path:
            result, kind = self.result, self.panel.kind
            inputs = self.inputs
            revision, steps = self.revision, self.steps

            def write():
                if kind == "study":
                    self.client.export_study(path, revision, result["name"], steps, inputs=inputs)
                else:
                    export(path, result)

            self.jobs.submit(write, lambda _: self.message.set(f"Exported {path}"),
                             read=False, phase="Exporting result")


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


def main():
    parser = argparse.ArgumentParser(description="Edit a Millrace study and compare immutable revisions")
    parser.add_argument("--locale", default="en", help="Language tag for reports and controls")
    parser.add_argument("--host", default="target/release/millrace")
    parser.add_argument("--source", type=Path, help="Standalone entry module")
    parser.add_argument("--study", help="Select a named study on launch")
    parser.add_argument("--steps", type=int, default=DEFAULT_STEPS,
                        help="Derivation step limit for both revisions (default 1024)")
    jobs = parser.add_mutually_exclusive_group()
    jobs.add_argument("--manifest", type=Path)
    jobs.add_argument("--research", type=Path)
    parser.add_argument("--compare", type=Path, help="Open a revised file with --source as baseline")
    parser.add_argument("--through", type=int, help="Inclusive simulation tick. Load the adjacent JSON job by default")
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    if not 1 <= args.steps <= 1_000_000 or (args.through is not None and args.through < 0):
        parser.error("Use 1–1000000 steps and a nonnegative tick")
    if args.compare and (args.research or not args.source):
        parser.error("Use --compare with --source and without --research")
    if not args.source:
        args.source = Path("docs/language/examples/rebalancing.mr")
        if not args.research and not args.manifest:
            args.manifest = Path("examples/markets/fund.json")
            if args.through is None:
                args.through = 12
    if args.through is not None and not args.research:
        args.manifest = args.manifest or args.source.with_suffix(".json")

    with Connection(args.host, locale=args.locale) as session:
        job = json.loads(args.manifest.read_bytes()) if args.manifest else None
        built = session.build({args.source: args.source.read_text(encoding="utf-8")}, job)
        baseline = None
        if args.compare:
            baseline = built["revision"]
            built = session.build({args.compare: args.compare.read_text(encoding="utf-8")}, job, base=baseline)
        if args.research:
            report = session.call("research", revision=built["revision"],
                                  job=json.loads(args.research.read_bytes()))
            if not report.get("source"):
                parser.error(f"No hypothesis generated ({report['status']})")
            built = session.build({"generated.mr": report["source"]}, base=built["revision"])
        graph = session.inspect(built["revision"])
        args.through = simulation_clock(graph["plan"], args.through)
        root = tk.Tk()
        if args.smoke:
            root.withdraw()
        app = Studio(root, session, built["revision"], args.through,
                     steps=args.steps, name=args.study, baseline=baseline, graph=graph)
        if args.study and args.study not in app.studies:
            parser.error("Unknown study. Available studies: " + ", ".join(app.studies))
        if args.smoke:
            if args.research:
                hypothesis = next(n for n in app.nodes.values() if n["role"] == "hypothesis")
                app.focus(hypothesis["id"])
                app.study.set(hypothesis["name"])
                app.evaluate()
                app.jobs.drain()
                assert app.result["finding"]
                print("Generated hypothesis inspection passed")
            elif args.compare:
                app.compare_study()
                app.jobs.drain()
                assert "verdict" in app.result["comparison"]
                print("Study comparison passed")
            elif args.manifest is None:
                if app.studies:
                    if session.study_sources(app.revision, app.study.get()):
                        app.inspect_inputs()
                        app.jobs.drain()
                        assert app.result["rows"]
                    else:
                        app.evaluate()
                        app.jobs.drain()
                        assert app.result["finding"]
                print("Source inspection passed")
            elif args.manifest == Path("examples/markets/fund.json") and args.through == 12:
                smoke(app)
            else:
                app.simulate()
                app.jobs.drain()
                assert app.run and app.panel.kind == "simulation"
                print("Simulation inspection passed")
            root.destroy()
        else:
            root.mainloop()
        app.jobs.close()


if __name__ == "__main__":
    try:
        main()
    except (HostError, OSError, ValueError) as error:
        report_failure(error)
        raise SystemExit(1) from None
