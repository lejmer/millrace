"""The report is a view. Keep the original host reply for navigation and export."""
import json
import tkinter as tk
from tkinter import ttk

import evidence
from millrace import PAGE

WINDOW = 32768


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
        self.text = tk.Text(self, width=46, height=16, wrap="word", takefocus=True,
                            highlightthickness=2, highlightcolor="#89e7cc", highlightbackground="#112b39", padx=16, pady=12,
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

        self.text.bind("<F6>", self.next_location)
        self.text.bind("<Return>", self.activate)
        self.text.bind("<Tab>", lambda _: self.traverse(1))
        self.text.bind("<Shift-Tab>", lambda _: self.traverse(-1))
        self.text.bind("<Control-Next>", lambda _: self.turn(self.next))
        self.text.bind("<Control-Prior>", lambda _: self.turn(self.previous))

    def turn(self, button):
        button.invoke()
        return "break"

    def traverse(self, step):
        target = self.text.tk_focusNext() if step > 0 else self.text.tk_focusPrev()
        target.focus_set()
        return "break"

    def next_location(self, event=None):
        if self.links:
            current = int(self.text.index("insert").split(".")[0])
            line = next((n for n in self.links if int(n) > current), next(iter(self.links)))
            self.text.mark_set("insert", f"{line}.0")
            self.text.tag_remove("sel", "1.0", "end")
            self.text.tag_add("sel", "insert", "insert lineend")
            self.text.see("insert")
        return "break"

    def activate(self, event=None):
        line = self.text.index("insert").split(".")[0]
        if line in self.links:
            self.navigate(self.links[line])
        return "break"

    def follow(self, event):
        line = self.text.index(f"@{event.x},{event.y}").split(".")[0]
        if line in self.links:
            self.navigate(self.links[line])

    def show(self, result, kind, *, index=None, keep_view=False):
        backwards = keep_view and result["offset"] < self.result["offset"]
        self.result, self.kind, self.index = result, kind, index
        if not keep_view:
            self.view.set("Report")
        self.render(last=backwards)

    def move(self, delta):
        if delta > 0 and self.more:
            self.window += 1
            self._display(next(self.windows))
        elif delta < 0 and self.window:
            # Recreate only this host page instead of retaining formatted history.
            self.windows = self._windows()
            self.window -= 1
            for _ in range(self.window + 1):
                frame = next(self.windows)
            self._display(frame)
        elif self.kind == "study":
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
                plan = result["simulation"]
                yield "body", f"Ticks {plan['start']}–{result['through']} inclusive · {plan['hz']} Hz"
                if plan["trace"]:
                    yield "body", "Simulate, move the timeline and explain a record. Simulate an edit to find the first divergence."
                else:
                    yield "hint", "Trace recording is disabled for this job. Compare final summaries."
            if not result["studies"] and not result["simulation"]:
                yield "body", "Select a declaration to inspect its source and dependencies. No study or simulation is available."
            yield from evidence.diagnostics(result["diagnostics"])

    def render(self, last=False):
        self.windows = self._windows()
        self.window = 0
        frame = next(self.windows)
        if last:
            for frame in self.windows:
                self.window += 1
        self._display(frame)

    def _windows(self):
        # Split the local presentation independently of the transport page.
        # Look ahead by one fragment so a full last window has no phantom Next.
        parts = []
        first = current = final = None
        remaining = WINDOW
        for tag, value in self.lines():
            if tag == "ordinal":
                current = value
                continue
            site = None
            if tag == "location":
                site = value
                value = f"{site['uri']}:{site['range']['start']['line'] + 1}"
                if (site["file"], site["uri"], site["version"]) not in self.sources:
                    tag, site = "hint", None
            if tag != "raw":
                value = value.translate({0x2068: None, 0x2069: None}) + "\n"

            start = 0
            while start < len(value):
                if not remaining or (parts and tag != "raw" and len(value) - start > remaining):
                    yield parts, first, final, True
                    parts, first, final, remaining = [], None, None, WINDOW
                fragment = value[start:start + remaining]
                parts.append((tag, fragment, site))
                if current is not None:
                    first = first or current
                    final = current
                remaining -= len(fragment)
                start += len(fragment)
        yield parts, first, final, False

    def _display(self, frame):
        parts, first, final, self.more = frame
        self.text.configure(state="normal")
        self.text.delete("1.0", "end")
        self.links.clear()
        if self.view.get() == "JSON":
            self.text.insert("end", "".join(value for _, value, _ in parts), "raw")
        else:
            for tag, value, site in parts:
                if site:
                    self.links[self.text.index("end-1c").split(".")[0]] = site
                if tag == "field" and "\t" in value:
                    key, content = value.split("\t", 1)
                    self.text.insert("end", key + "\t", "key", content, tag)
                else:
                    self.text.insert("end", value, tag)
        self.text.mark_set("insert", "1.0")
        self.text.yview_moveto(0)
        self.text.configure(state="disabled")

        offset = total = 0
        if self.kind == "study":
            offset = self.result["offset"]
            total = max(self.result["case_count"], (self.result["evidence"] or {}).get("count", 0))
        back = self.window or offset
        onward = self.more or offset + PAGE < total
        self.previous.configure(state="normal" if back else "disabled")
        self.next.configure(state="normal" if onward else "disabled")
        if back or onward:
            label = f"Page {offset // PAGE + 1}   ·   Part {self.window + 1}"
            if first and first[0] != final[0]:
                label = f"{first[0]} {first[1]}–{final[0]} {final[1]}"
            if first and first[0] == final[0]:
                label = f"{first[0]} {first[1]}–{final[1]}   ·   Part {self.window + 1}"
            self.range.configure(text=label)
            if not self.page.winfo_manager():
                self.page.pack(fill="x", side="bottom", before=self.text)
        else:
            self.page.pack_forget()
