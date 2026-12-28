"""Blocking Millrace v1 client. No third-party dependencies."""

import argparse
import json
import os
import tempfile
from pathlib import Path
import secrets
import subprocess
import sys
import threading
from typing import Final, Optional, TypedDict


DEFAULT_STEPS = 1024
PAGE = 256
ATTACHMENT_BYTES: Final = 3 << 20
ATTACHMENT_COUNT: Final = 8


def read_attachments(files: dict[str, Path], limit_message: str) -> dict[str, bytes]:
    """Capture only user-selected files and keep their original bytes for paging."""
    if len(files) > ATTACHMENT_COUNT:
        raise ValueError(limit_message)

    remaining = ATTACHMENT_BYTES
    result: dict[str, bytes] = {}

    for name, path in files.items():
        with path.open("rb") as stream:
            payload = stream.read(remaining + 1)

        remaining -= len(payload)

        if remaining < 0:
            raise ValueError(limit_message)

        result[name] = payload

    return result


class PlanRow(TypedDict):
    source: str
    name: str
    role: str
    site: Optional[dict]
    details: dict


class StudyPlan(TypedDict):
    name: str
    model: str
    offset: int
    total: int
    rows: list[PlanRow]


class HostError(Exception):
    def __init__(self, detail):
        self.detail = detail
        super().__init__(detail["code"])


def report_failure(error):
    """Report CLI startup and client failures without exposing a Python traceback."""
    if isinstance(error, HostError):
        print(f"Host request failed ({error}).", file=sys.stderr)
        for issue in error.detail.get("diagnostics", []):
            site = issue.get("site", {})
            start = site.get("range", {}).get("start", {})
            print(f"{site.get('uri', 'source')}:{start.get('line', 0) + 1}  "
                  f"{issue['code']}  {issue['message']}", file=sys.stderr)
    elif isinstance(error, FileExistsError):
        print("Choose a new destination. The existing file is unchanged.", file=sys.stderr)
    else:
        print(error, file=sys.stderr)


class Connection:
    """One trusted private transport. Each request and reply is indivisible."""

    def __init__(self, executable="millrace", *, store=None, lag=256, memory_bytes=None, locale=None):
        args = [executable, "host", "--lag", str(lag)]
        if locale is not None:
            args.extend(["--locale", locale, "--client-labels"])
        if store is not None:
            args.extend(["--store", store])
        if memory_bytes is not None:
            args.extend(["--memory-bytes", str(memory_bytes)])
        self.lock = threading.Lock()
        self.writer = threading.Lock()
        self.active = None
        self.process = subprocess.Popen(args, stdin=-1, stdout=-1)
        try:
            self.owner = Session(self, self._read())
        except BaseException:
            self.close()
            raise

    def _read(self):
        line = self.process.stdout.readline()
        if not line:
            raise ConnectionError("Host disconnected")
        reply = json.loads(line)
        if reply.get("v") != 1:
            raise ConnectionError("Incompatible host protocol")
        return reply

    def cancel(self, session):
        # The pipe reader consumes this notification without a second reply.
        with self.writer:
            if self.active and self.active[0] == session:
                self.process.stdin.write(json.dumps({"cancel": self.active[1]}).encode() + b"\n")
                self.process.stdin.flush()

    def request(self, frame):
        interruptible = frame["command"]["op"] in {
            "compare",
            "compare_studies",
            "explain",
            "inspect",
            "series",
            "study",
            "study_inputs",
            "study_plan",
        }
        if interruptible:
            frame["cancel_key"] = secrets.token_hex(32)
        data = json.dumps(frame, separators=(",", ":"), ensure_ascii=False, allow_nan=False).encode()
        if len(data) >= 8 << 20:
            raise ValueError("Host frame exceeds 8 MiB")
        with self.lock:
            with self.writer:
                self.process.stdin.write(data + b"\n")
                self.process.stdin.flush()
                if interruptible:
                    self.active = (frame["session"], frame["cancel_key"])
            try:
                reply = self._read()
            finally:
                with self.writer:
                    self.active = None
        if "error" in reply:
            raise HostError(reply["error"])
        return reply["ok"]

    def close(self):
        try:
            self.process.stdin.close()
        finally:
            self.process.stdout.close()
            self.process.wait()

    def __enter__(self):
        return self.owner

    def __exit__(self, *exc):
        self.close()


class Session:
    def __init__(self, transport, grant):
        self._transport = transport
        self._auth = {k: grant[k] for k in ("v", "session", "key")}
        self.id = grant["session"]
        self.labels = grant.get("labels", {})

    def cancel(self):
        self._transport.cancel(self.id)

    def call(self, op, *, retry=None, **args):
        frame = dict(self._auth, command=dict(op=op, **args))
        if retry is not None:
            frame["retry"] = retry
        return self._transport.request(frame)

    def grant(self, target, *, actor):
        return Session(self._transport, self.call("grant", target=target, actor=actor))

    def build(self, files, manifest=None, base=0):
        documents = [dict(uri=str(uri), text=text) for uri, text in files.items()]
        return self.call("build", files=documents, manifest=manifest, base=base)

    def refactor(self, base, files, moves, manifest=None):
        documents = [dict(uri=str(uri), text=text) for uri, text in files.items()]
        return self.call("refactor", base=base, files=documents, moves=moves, manifest=manifest)

    def inspect(self, revision):
        return self.call("inspect", revision=revision)

    def edit(self, base, element, text):
        return self.call("edit", base=base, element=element, text=text)

    def study_plan(self, revision: int, name: str, offset: int = 0) -> StudyPlan:
        return self.call(
            "study_plan",
            revision=revision,
            name=name,
            offset=offset,
        )

    def study_sources(self, revision: int, name: str) -> dict[str, str]:
        providers: dict[str, str] = {}
        selected: dict[str, str] = {}
        offset = 0

        while True:
            page = self.study_plan(revision, name, offset)

            for row in page["rows"]:
                source = row["source"]

                if row["role"] == "dataset":
                    providers[source] = row["details"]["provider"]
                elif row["role"] == "lookup":
                    selected[source] = providers[source]

            offset += len(page["rows"])

            if offset >= page["total"]:
                return selected

            if not page["rows"]:
                raise ConnectionError("Incomplete observation plan")

    def study_page(
        self,
        revision: int,
        name: str,
        steps: int = DEFAULT_STEPS,
        offset: int = 0,
        *,
        inputs: Optional[dict[str, bytes]] = None,
    ) -> dict:
        if inputs:
            if len(inputs) > ATTACHMENT_COUNT or sum(map(len, inputs.values())) > ATTACHMENT_BYTES:
                raise ValueError(self.labels.get("ui-attachment-limit", "Study input limit exceeded"))

            return self.call(
                "study_inputs",
                revision=revision,
                name=name,
                steps=steps,
                offset=offset,
                inputs=[(source, payload.hex()) for source, payload in inputs.items()],
            )

        return self.call("study", revision=revision, name=name, steps=steps, offset=offset)

    def study(
        self,
        revision: int,
        name: str,
        steps: int = DEFAULT_STEPS,
        *,
        inputs: Optional[dict[str, bytes]] = None,
    ) -> dict:
        args = dict(revision=revision, name=name, steps=steps, inputs=inputs)
        report = self.study_page(**args)
        evidence = report["evidence"] or {}
        end = max(report["case_count"], evidence.get("count", 0))
        for offset in range(PAGE, end, PAGE):
            page = self.study_page(offset=offset, **args)
            report["cases"].extend(page["cases"])
            for key in ("proofs", "steps"):
                if key in evidence:
                    evidence[key].extend(page["evidence"][key])
        return report

    def export_study(
        self,
        path: str | Path,
        revision: int,
        name: str,
        steps: int = DEFAULT_STEPS,
        *,
        inputs: Optional[dict[str, bytes]] = None,
    ) -> None:
        """Write the same document as study(), keeping only a page of rows."""
        def write(out):
            first = self.study_page(revision, name, steps, inputs=inputs)
            evidence = first["evidence"] or {}

            def array(parent, key, count):
                out.write("[")
                for offset in range(0, count, PAGE):
                    page = first if not offset else self.study_page(revision, name, steps, offset, inputs=inputs)
                    values = (page if parent is first else page["evidence"])[key]
                    if len(values) != min(PAGE, count - offset):
                        raise ConnectionError("Incomplete study page")
                    for i, value in enumerate(values, offset):
                        if i:
                            out.write(",")
                        json.dump(value, out, ensure_ascii=False, allow_nan=False)
                out.write("]")

            def fields(obj):
                out.write("{")
                for i, (key, value) in enumerate(obj.items()):
                    if i:
                        out.write(",")
                    out.write(json.dumps(key) + ":")
                    if key == "cases":
                        array(obj, key, first["case_count"])
                    elif key == "evidence" and value is not None:
                        fields(value)
                    elif obj is evidence and key in ("proofs", "steps"):
                        array(obj, key, evidence["count"])
                    else:
                        json.dump(value, out, ensure_ascii=False, allow_nan=False)
                out.write("}")

            fields(first)
            out.write("\n")

        write_new(path, write)

    def compare_studies(self, left, right, name, steps=DEFAULT_STEPS):
        return self.call("compare_studies", left=left, right=right, name=name, steps=steps)

    def start(self, revision):
        return Run(self, **self.call("start", revision=revision))

    def attach(self, target):
        return Run(self, target, self.call("snapshot", target=target)["state"])

    def watch(self, target, last=None):
        if last is None:
            return self.call("snapshot", target=target)
        reply = self.call("changes", target=target, cursor=last["cursor"])
        if reply["previous"] != last["cursor"] or reply["position"] != last["position"] + 1:
            raise ConnectionError("Missing or reordered response")
        return reply


class Run:
    def __init__(self, session, target, status):
        self.session = session
        self.target = target
        self.status = status

    def _command(self, op, **args):
        return self.session.call(op, target=self.target, **args)

    def control(self, kind, **args):
        self.status = self._command("control", version=self.status["version"],
                                    action=dict(kind=kind, **args))
        return self.status

    def advance(self, through, quantum=4096):
        self.control("resume", through=through, quantum=quantum)
        while self.status["running"] is not None:
            self.control("continue", quantum=quantum)
        return self.status

    def release(self):
        return self._command("release", version=self.status["version"])

    def checkpoint(self):
        return self._command("checkpoint", version=self.status["version"])

    def branch(self, checkpoint):
        return Run(self.session, **self._command("branch", checkpoint=checkpoint))

    def compare(self, other):
        return self.session.call("compare", left=self.target, right=other.target)

    def series(self, name, first=0, periods=256):
        """Read a window of complete periods, pinned to one control revision."""
        offset = 0
        version = self.status.get("version")
        while True:
            page = self._command("series", name=name, first=first, periods=periods,
                                 version=version, offset=offset)
            yield from page["rows"]
            if page["next"] is None:
                return
            version, offset = page["version"], page["next"]

    def explain(self, index):
        return self._command("explain", index=index)

    def columns(self):
        offset = 0
        while True:
            page = self._command("columns", version=self.status["version"], offset=offset)
            yield page
            offset += max(len(page["balances"]), len(page["state"]))
            if offset >= max(page["balance_count"], page["state_count"]):
                return

    def records(self, offset=0):
        end = self.status["records"]
        while offset < end:
            page = self._command("trace", offset=offset)["records"]
            if not page:
                raise ConnectionError("Incomplete history")
            yield from page[:end - offset]
            offset += len(page)


def write_new(path, write):
    """Publish to a fresh destination. Never truncate a source or earlier result."""
    path = Path(path)
    with tempfile.TemporaryDirectory(dir=path.parent) as stage:
        temporary = Path(stage) / "output"
        with temporary.open("x", encoding="utf-8", newline="") as output:
            write(output)
        # Windows rename and POSIX link both reject an existing destination.
        if os.name == "nt":
            temporary.rename(path)
        else:
            os.link(temporary, path)


def export(path, report):
    def write(output):
        json.dump(report, output, indent=2, ensure_ascii=False, allow_nan=False)
        output.write("\n")

    write_new(path, write)


def main():
    parser = argparse.ArgumentParser(description="Inspect, run and compare Millrace studies")
    parser.add_argument("source", type=Path)
    parser.add_argument("--host", default="millrace")
    parser.add_argument("--manifest", type=Path)
    parser.add_argument("--study")
    parser.add_argument("--steps", type=int, default=DEFAULT_STEPS)
    parser.add_argument("--through", type=int)
    parser.add_argument("--explain", type=int, metavar="RECORD",
                        help="Replay a committed record by zero-based index in each run")
    parser.add_argument("--compare", type=Path, help="Second source using the same inputs")
    parser.add_argument("--export", type=Path)
    args = parser.parse_args()
    if not 1 <= args.steps <= 1_000_000:
        parser.error("--steps must be between 1 and 1000000")
    if args.through is not None:
        if args.through < 0:
            parser.error("--through requires a nonnegative tick")
        args.manifest = args.manifest or args.source.with_suffix(".json")
    if args.explain is not None and (args.through is None or args.explain < 0):
        parser.error("--explain needs --through and a nonnegative record index")
    manifest = json.loads(args.manifest.read_bytes()) if args.manifest else None
    with Connection(args.host) as client:
        report = {}
        runs = []
        for base, path in enumerate(filter(None, (args.source, args.compare))):
            item = client.build({path: path.read_text(encoding="utf-8")}, manifest, base)
            report["right" if base else "left"] = item
            revision = item["revision"]
            if args.study:
                item["study"] = client.study(revision, args.study, args.steps)
            if args.through is not None:
                run = client.start(revision)
                runs.append(run)
                run.advance(args.through)
                item["state"] = client.watch(run.target)["state"]
                if args.explain is not None:
                    if args.explain >= run.status["records"]:
                        parser.error(f"No record {args.explain} in {path} at tick {args.through}")
                    item["explanation"] = run.explain(args.explain)
                item["diagnostics"].extend(run.status.get("diagnostics", []))
            elif not args.study:
                item["graph"] = client.inspect(revision)
        if len(runs) == 2:
            report["comparison"] = runs[0].compare(runs[1])
        if args.compare and args.study:
            report["studies"] = client.compare_studies(1, 2, args.study, args.steps)
        if args.export:
            export(args.export, report)
        else:
            print(json.dumps(report, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (HostError, OSError, ValueError) as error:
        report_failure(error)
        raise SystemExit(1) from None
