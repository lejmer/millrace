"""The report is a view. Keep the original host reply for navigation and export."""
import json
import tkinter as tk
from tkinter import ttk

import evidence
from millrace import PAGE


class ReportPane(ttk.Frame):
    def __init__(self, parent, request_page, navigate):
        super().__init__(parent)
        self.request_page = request_page
        self.navigate = navigate
        self.links = {}
        self.view = tk.StringVar(value="Report")
        self.page = ttk.Frame(self)
        self.previous = ttk.Button(self.page, text="Previous", command=lambda: self.move(-PAGE))
        self.previous.pack(side="left")
        self.next = ttk.Button(self.page, text="Next", command=lambda: self.move(PAGE))
        self.next.pack(side="right")
        self.range = ttk.Label(self.page, anchor="center")
        self.range.pack(fill="x")

        tabs = ttk.Frame(self)
        tabs.pack(fill="x")
        for label in ("Report", "Evidence", "JSON"):
            ttk.Radiobutton(tabs, text=label, value=label, variable=self.view,
                            command=self.render, style="Toolbutton").pack(side="left", padx=2)
        scroll = ttk.Scrollbar(self)
        scroll.pack(side="right", fill="y", pady=6)
        self.text = tk.Text(self, width=46, height=16, wrap="word", padx=16, pady=12,
                            background="#112b39", foreground="#e1f4ef", relief="flat",
                            font=("Segoe UI", 10), tabs=("114p",), yscrollcommand=scroll.set)
        self.text.pack(fill="both", expand=True, pady=6)
        scroll.configure(command=self.text.yview)
        for tag, size, colour, gap in [
            ("title", 15, "#ffffff", 2), ("finding", 12, "#89e7cc", 6),
            ("section", 10, "#9cd6ff", 14), ("hint", 10, "#b2cbd4", 5),
            ("body", 10, "#e1f4ef", 5), ("field", 10, "#ffe6b4", 4),
        ]:
            weight = "bold" if tag in ("title", "section", "finding") else "normal"
            self.text.tag_configure(tag, font=("Segoe UI", size, weight), foreground=colour, spacing1=gap)
        self.text.tag_configure("key", foreground="#b7dfec")
        self.text.tag_configure("raw", font=("Consolas", 10))

        self.text.tag_configure("location", foreground="#9cd6ff", underline=True)
        self.text.tag_bind("location", "<Button-1>", self.follow)

    def follow(self, event):
        line = self.text.index(f"@{event.x},{event.y}").split(".")[0]
        if line in self.links:
            self.navigate(self.links[line])

    def show(self, result, kind, *, index=None, keep_view=False):
        self.result, self.kind, self.index = result, kind, index
        if not keep_view:
            self.view.set("Report")
        self.page.pack_forget()
        if kind == "study":
            count = max(result["case_count"], (result["evidence"] or {}).get("count", 0))
            if count > PAGE:
                start = result["offset"]
                self.range.configure(text=f"{start + 1}–{min(start + PAGE, count)} of {count}")
                self.previous.configure(state="normal" if start else "disabled")
                self.next.configure(state="normal" if start + PAGE < count else "disabled")
                self.page.pack(fill="x", side="bottom", before=self.text)
        self.render()

    def move(self, delta):
        self.request_page(self.result["offset"] + delta)

    def lines(self):
        result = self.result
        if self.view.get() == "JSON":
            for chunk in json.JSONEncoder(indent=2, ensure_ascii=False).iterencode(result):
                yield "raw", chunk
            return
        detailed = self.view.get() == "Evidence"
        if self.kind == "study":
            yield from evidence.study(result, detailed)
        elif self.kind == "comparison":
            yield from evidence.comparison(result)
            if detailed:
                for side in ("left", "right"):
                    ctx = result["comparison"][side + "_context"]
                    yield "section", f"Revision {result[side]}   ·   question and premises"
                    yield "body", ctx.get("target") or "Recorded outcomes"
                    for premise in ctx["premises"].values():
                        yield "body", (premise.get("source") or "").strip()
                    for condition in ctx["conditions"]:
                        yield "body", condition.strip()
        elif self.kind == "simulation":
            yield from evidence.simulation(result)
            if detailed:
                for side in ("left", "right"):
                    info = result[side]
                    yield "section", "Baseline" if side == "left" else "Current"
                    yield "field", f"Trades\t{info['trade_count']}"
                    yield "field", f"Pending\t{info['pending']}"
                    yield "hint", info["digest"]
        elif self.kind == "explain":
            yield from evidence.record(result["index"], result["record"], result)
            if detailed:
                for item in result.get("catalogue", []):
                    yield "section", item["name"]
                    yield "body", item["text"].strip()
        elif self.kind == "record":
            yield from evidence.record(self.index, result)
        elif self.kind == "error":
            yield "title", "Request failed"
            yield "body", result.get("message", result.get("code", "Unknown error"))
            yield from evidence.diagnostics(result.get("diagnostics"))
        else:
            yield "title", result["module"]
            yield "finding", f"Revision {result['revision']}   ·   ready"
            if result["studies"]:
                yield "section", "Explore a question"
                yield "body", "Choose a study above and run it. Open Evidence for conditions and witnesses."
                yield "body", "Edit a declaration, apply it, then compare the same study against the baseline."
            if result["simulation"]:
                yield "section", "Explore a simulation"
                yield "body", "Simulate, move the timeline and explain a record. Simulate an edit to find the first divergence."
            if not result["studies"] and not result["simulation"]:
                yield "body", "Select a declaration to inspect its source and dependencies. No study or simulation is available."
            yield from evidence.diagnostics(result["diagnostics"])

    def render(self):
        self.text.configure(state="normal")
        self.text.delete("1.0", "end")
        self.links.clear()
        remaining = 32768
        raw = []
        for tag, value in self.lines():
            if tag == "location":
                site = value
                value = f"{site['uri']}:{site['range']['start']['line'] + 1}"
                if (site["file"], site["uri"], site["version"]) in self.sources:
                    line = self.text.index("end-1c").split(".")[0]
                    self.links[line] = site
                else:
                    tag = "hint"
            if tag != "raw":
                value = value.translate({0x2068: None, 0x2069: None})
            if tag == "raw":
                raw.append(value[:remaining])
            elif tag == "field":
                key, _, content = value[:remaining].partition("\t")
                self.text.insert("end", key + "\t", "key", content + "\n", tag)
            else:
                self.text.insert("end", value[:remaining] + "\n", tag)
            remaining -= len(value) + (tag != "raw")
            if remaining <= 0:
                break
        if raw:
            self.text.insert("end", "".join(raw), "raw")
        if remaining <= 0:
            self.text.insert("end", "\n… Preview limited. Export the result for all evidence.", "hint")
        self.text.configure(state="disabled")
