"""Run against the release server from the workspace root."""
import json
from pathlib import Path
import subprocess
import sys

server = subprocess.Popen([sys.argv[1] if len(sys.argv) > 1 else "target/release/millrace-lsp"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE)


def send(method, params, i=None):
    msg = dict(jsonrpc="2.0", method=method, params=params)
    if i is not None:
        msg["id"] = i
    data = json.dumps(msg).encode()
    server.stdin.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
    server.stdin.flush()


def receive():
    size = int(server.stdout.readline().split(b":")[1])
    assert server.stdout.readline() == b"\r\n"
    return json.loads(server.stdout.read(size))


def edit(version, a, b, text):
    start = dict(line=0, character=a)
    end = dict(line=0, character=b)
    params = dict(textDocument=dict(uri=uri, version=version),
                  contentChanges=[dict(range=dict(start=start, end=end), text=text)])
    send("textDocument/didChange", params)


def fund_warning(report):
    assert [(d["code"], d["severity"]) for d in report["diagnostics"]] == [("MR-W001", 2)]


try:
    send("initialize", dict(locale="sv-SE"), 1)
    assert receive()["result"]["capabilities"]["positionEncoding"] == "utf-16"
    send("initialized", {})
    uri = "file:///research/rebalancing.mr"
    source = Path("docs/language/examples/rebalancing.mr").read_text(encoding="utf-8")
    send("textDocument/didOpen", dict(textDocument=dict(uri=uri, version=1, text=source)))
    fund_warning(receive()["params"])
    doc = dict(textDocument=dict(uri=uri))
    send("textDocument/documentSymbol", doc, 2)
    assert "RebalancingFund" in [s["name"] for s in receive()["result"]]
    lines = source.splitlines()
    line = next(i for i, s in enumerate(lines) if "target_b -" in s)
    position = dict(line=line, character=lines[line].index("target_b"))
    send("textDocument/definition", dict(**doc, position=position), 11)
    definition = receive()["result"]
    assert "def target_b" in lines[definition["range"]["start"]["line"]]
    send("textDocument/completion", dict(**doc, position=position), 12)
    assert "weight_b" in [item["label"] for item in receive()["result"]]
    edit(2, 0, 6, "😀")
    d = receive()["params"]
    assert d["version"] == 2 and d["diagnostics"][0]["range"]["end"]["character"] == 2
    edit(2, 0, 2, "stale")
    edit(3, 0, 2, "module")
    d = receive()["params"]
    assert d["version"] == 3
    fund_warning(d)
    send("textDocument/semanticTokens/full", doc, 3)
    assert len(receive()["result"]["data"]) % 5 == 0
    send("textDocument/formatting", doc, 4)
    assert isinstance(receive()["result"], list)
    for version, text in [(4, source.replace("0.40", "1.00")), (5, source)]:
        send("textDocument/didChange", dict(textDocument=dict(uri=uri, version=version),
                                            contentChanges=[dict(text=text)]))
        report = receive()["params"]
        assert report["version"] == version
        if version == 4:
            assert any(d["code"] == "MR-C005" and d["severity"] == 1 for d in report["diagnostics"])
        else:
            fund_warning(report)
    edit(6, 0, 0, "// 😃\n" * 30000)
    fund_warning(receive()["params"])
    send("textDocument/semanticTokens/full", doc, 5)
    send("$/cancelRequest", dict(id=5))
    assert receive()["error"]["code"] == -32800
    send("textDocument/didClose", doc)
    assert not receive()["params"]["diagnostics"]
    lib = "file:///limits.mr"
    client = "file:///client.mr"
    provider = "module limits; export type P = rational requires(value <= 1);"
    consumer = "module client; using limits; const p: P = P(0.75);"
    for path, text in [(lib, provider), (client, consumer)]:
        send("textDocument/didOpen", dict(textDocument=dict(uri=path, version=1, text=text)))
        assert not receive()["params"]["diagnostics"]
    for version, text in [(2, provider.replace("<= 1", "<= 0.5")), (3, provider)]:
        send("textDocument/didChange", dict(textDocument=dict(uri=lib, version=version),
                                            contentChanges=[dict(text=text)]))
        changes = [receive()["params"] for _ in range(2)]
        consumers = next(x for x in changes if x["uri"] == client)
        assert consumers["version"] == 1
        if version == 2:
            d = consumers["diagnostics"][0]
            assert d["code"] == "MR-B008" and d["relatedInformation"][0]["location"]["uri"] == lib
        else:
            assert not consumers["diagnostics"]
    send("shutdown", {}, 6)
    assert receive()["result"] is None
    send("exit", {})
    assert server.wait(timeout=5) == 0
    print("Editor transcript passed")
finally:
    if server.poll() is None:
        server.kill()
        server.wait()
