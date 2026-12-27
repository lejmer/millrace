"""Blocking Millrace v1 client. No third-party dependencies."""

import argparse
import json
from pathlib import Path
import secrets
import subprocess
import threading


class HostError(Exception):
    def __init__(self, detail):
        self.detail = detail
        super().__init__(detail["code"])


class Connection:
    """One trusted private transport. Each request and reply is indivisible."""

    def __init__(self, executable="millrace", *, store=None, lag=256, memory_bytes=None):
        args = [executable, "host", "--lag", str(lag)]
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
        interruptible = frame["command"]["op"] in {"explain", "study", "compare", "compare_studies", "inspect", "series"}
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

    def study(self, revision, name, steps=128):
        args = dict(revision=revision, name=name, steps=steps)
        report = self.call("study", **args)
        evidence = report["evidence"] or {}
        end = max(report["case_count"], evidence.get("count", 0))
        for offset in range(256, end, 256):
            page = self.call("study", offset=offset, **args)
            report["cases"].extend(page["cases"])
            for key in ("proofs", "steps"):
                if key in evidence:
                    evidence[key].extend(page["evidence"][key])
        return report

    def compare_studies(self, left, right, name, steps=128):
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


def export(path, report):
    Path(path).write_text(json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False) + "\n",
                          encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description="Inspect, run and compare Millrace studies")
    parser.add_argument("source", type=Path)
    parser.add_argument("--host", default="millrace")
    parser.add_argument("--manifest", type=Path)
    parser.add_argument("--study")
    parser.add_argument("--steps", type=int, default=128)
    parser.add_argument("--through", type=int)
    parser.add_argument("--compare", type=Path, help="Second source using the same inputs")
    parser.add_argument("--export", type=Path)
    args = parser.parse_args()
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
    main()
