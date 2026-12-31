"""Run against the release server from the workspace root."""

from pathlib import Path
import json
import subprocess
import sys

server = subprocess.Popen(
    [sys.argv[1] if len(sys.argv) > 1 else "target/release/millrace-lsp"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
)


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

    params = dict(
        textDocument=dict(uri=uri, version=version),
        contentChanges=[dict(range=dict(start=start, end=end), text=text)],
    )

    send("textDocument/didChange", params)


def fund_warning(report):
    assert [(d["code"], d["severity"]) for d in report["diagnostics"]] == [("MR-W001", 2)]
    assert "Beroende saknas" in report["diagnostics"][0]["message"]


def check_documentation() -> None:
    uri = "file:///quotes.mr"
    document = {"uri": uri}
    source = """module quotes;

using std.probability.bernoulli;

/// Best available quote.
type Quote
{
    /// Price in öre.
    ///
    ///   Per share.
    price: int;
}

func read(quote: Quote) -> int
    = quote.price;
"""

    def check_hover(needle: str, expected: str) -> None:
        lines = source.splitlines()
        line = next(i for i, text in enumerate(lines) if needle in text)

        send(
            "textDocument/hover",
            dict(
                textDocument=document,
                position=dict(line=line, character=lines[line].index(needle)),
            ),
            52,
        )

        contents = receive()["result"]["contents"]

        assert contents == {"kind": "plaintext", "value": expected}, contents

    send(
        "textDocument/didOpen",
        dict(textDocument=dict(uri=uri, version=1, text=source.replace("\n", "\r\n"))),
    )

    assert not receive()["params"]["diagnostics"]

    check_hover("price;", "field price: int\n\nPrice in öre.\n\n  Per share.")
    check_hover("price:", "field price: int\n\nPrice in öre.\n\n  Per share.")

    send(
        "textDocument/completion",
        dict(textDocument=document, position=dict(line=13, character=6)),
        53,
    )

    entries = {item["label"]: item for item in receive()["result"]}

    assert entries["Quote"]["documentation"]["value"] == "Best available quote."
    assert "uniform draw" in entries["bernoulli"]["documentation"]["value"]
    assert "documentation" not in entries["quote"]

    send(
        "textDocument/didChange",
        dict(
            textDocument=dict(uri=uri, version=2),
            contentChanges=[dict(text=source.replace("öre", "cents"))],
        ),
    )

    assert not receive()["params"]["diagnostics"]

    check_hover("price;", "field price: int\n\nPrice in cents.\n\n  Per share.")
    send("textDocument/didClose", dict(textDocument=document))

    assert not receive()["params"]["diagnostics"]


def check_decision_cutoff() -> None:
    source = Path("examples/tour/inventory.mr").read_text(encoding="utf-8")
    uri = "file:///inventory.mr"
    document = {"uri": uri}
    late = source.replace("known_at(monday)", "known_at(tuesday)")

    send(
        "textDocument/didOpen",
        dict(textDocument=dict(uri=uri, version=1, text=source)),
    )

    assert not receive()["params"]["diagnostics"]

    for version, text in enumerate([late, source], start=2):
        send(
            "textDocument/didChange",
            dict(
                textDocument=dict(uri=uri, version=version),
                contentChanges=[dict(text=text)],
            ),
        )

        report = receive()["params"]
        assert report["version"] == version

        if version == 2:
            issue = report["diagnostics"][0]
            start = issue["range"]["start"]
            line = source.splitlines()[start["line"]]

            assert issue["code"] == "MR-C005"
            assert line[start["character"]:].startswith("available_at(")
        else:
            assert not report["diagnostics"]

    send("textDocument/didClose", dict(textDocument=document))
    assert not receive()["params"]["diagnostics"]


def check_standard_module_overlay() -> None:
    path = Path("stdlib/std/collections.mr").resolve()
    checkout = path.as_uri()
    other = path.with_name("another.mr").as_uri()
    bundled = "millrace:/std/collections.mr"
    importer = path.with_name("consumer.mr").as_uri()
    source = path.read_text(encoding="utf-8")

    def open_file(uri: str, text: str) -> None:
        send("textDocument/didOpen", dict(textDocument=dict(uri=uri, version=1, text=text)))

    def check_definition(expected: str, *updated: str) -> None:
        # A request after the edit also acts as a barrier for diagnostics.
        send(
            "textDocument/definition",
            dict(
                textDocument=dict(uri=importer),
                position=dict(line=2, character=10),
            ),
            42,
        )

        cleared: set[str] = set()

        while "params" in (message := receive()):
            report = message["params"]

            assert not report["diagnostics"], report

            cleared.add(report["uri"])

        assert {importer, *updated} <= cleared, cleared
        assert message["result"]["uri"] == expected, message

    open_file(importer, "module consumer;\n\nusing std.collections;\n")
    check_definition(bundled)

    open_file(checkout, source)
    check_definition(checkout, checkout)

    # A second authored declaration really is a duplicate.
    open_file(other, source)
    report = receive()["params"]

    assert report["uri"] == other

    (duplicate,) = report["diagnostics"]

    assert duplicate["code"] == "MR-B001"
    assert duplicate["relatedInformation"][0]["location"]["uri"] == checkout

    send("textDocument/didClose", dict(textDocument=dict(uri=checkout)))
    check_definition(other, checkout, other)

    send("textDocument/didClose", dict(textDocument=dict(uri=other)))
    check_definition(bundled, other)

    send("textDocument/didClose", dict(textDocument=dict(uri=importer)))

    assert not receive()["params"]["diagnostics"]


try:
    send("initialize", dict(locale="sv-SE"), 1)

    assert receive()["result"]["capabilities"]["positionEncoding"] == "utf-16"

    send("initialized", {})
    check_standard_module_overlay()
    check_documentation()
    check_decision_cutoff()

    # A rejected open must not leave a phantom document in the editor index.
    invalid = dict(uri="file:///invalid.mr")

    send("textDocument/didOpen", dict(textDocument=dict(**invalid, version=1)))
    send("textDocument/documentSymbol", dict(textDocument=invalid), 41)

    assert receive()["error"]["code"] == -32602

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
        send(
            "textDocument/didChange",
            dict(textDocument=dict(uri=uri, version=version),
            contentChanges=[dict(text=text)]),
        )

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

    provider = "module limits; export type P requires(value <= 1) = rational;"
    consumer = "module client; using limits; const p: P = P(0.75);"

    for path, text in [(lib, provider), (client, consumer)]:
        send("textDocument/didOpen", dict(textDocument=dict(uri=path, version=1, text=text)))
        assert not receive()["params"]["diagnostics"]

    for version, text in [(2, provider.replace("<= 1", "<= 0.5")), (3, provider)]:
        send(
            "textDocument/didChange",
            dict(textDocument=dict(uri=lib, version=version), contentChanges=[dict(text=text)]),
        )

        changes = [receive()["params"] for _ in range(2)]
        consumers = next(x for x in changes if x["uri"] == client)

        assert consumers["version"] == 1

        if version == 2:
            d = consumers["diagnostics"][0]
            assert d["code"] == "MR-B008" and d["relatedInformation"][0]["location"]["uri"] == lib
        else:
            assert not consumers["diagnostics"]

    local_uri = "file:///local.mr"

    source = (
        "module local; func sum(pos n:int)->int { let mut acc=0; "
        "for i in 0..n { let part=i; acc+=part; } return acc; }"
    )

    send("textDocument/didOpen", dict(textDocument=dict(uri=local_uri, version=1, text=source)))

    assert not receive()["params"]["diagnostics"]

    local_doc = dict(textDocument=dict(uri=local_uri))

    for use, declaration in [("i;", "i in"), ("part;", "part="), ("acc;", "acc=")]:
        position = dict(line=0, character=source.index(use))
        send("textDocument/definition", dict(**local_doc, position=position), 20)

        assert receive()["result"]["range"]["start"]["character"] == source.index(declaration)

    for use, expected in [("0..", {"acc"}), ("part;", {"acc", "part", "i"}), ("acc;", {"acc"})]:
        position = dict(line=0, character=source.index(use))
        send("textDocument/completion", dict(**local_doc, position=position), 21)
        labels = {item["label"] for item in receive()["result"]}

        assert labels & {"acc", "part", "i"} == expected, labels

    send("millrace/openHost", {}, 30)

    hello = receive()["result"]
    auth = {k: hello[k] for k in ("v", "session", "key")}

    def host(op, **args):
        send("millrace/host", dict(**auth, command=dict(op=op, **args)), 31)
        response = receive()

        assert "result" in response, response

        return response["result"]["ok"]

    text = Path("docs/language/examples/rebalancing.mr").read_text(encoding="utf-8")

    host("build", base=0, files=[dict(uri="file:///fund.mr", text=text)])

    assert host("study", revision=1, name="LotSizeEffect", steps=128)["cases"]

    guard = next(
        e for e in host("inspect", revision=1)["elements"]
        if e["id"].endswith("/definition/buy_lots")
    )

    updated = guard["text"].replace("if venue_open", "if !venue_open")
    host("edit", base=1, element=guard["id"], text=updated)

    for rev, declaration in [(2, updated), (1, guard["text"])]:
        historical = host("source", revision=rev, file=0)["text"]

        assert declaration in historical

        line = guard["site"]["range"]["start"]["line"]
        character = historical.splitlines()[line].index("whole_lots")
        found = host("locate", revision=rev, file=0, line=line, character=character)

        assert found["use"]["version"] == found["definition"]["version"] == rev
        assert found["definition"]["range"]["start"]["line"] == line - 1

    send("shutdown", {}, 6)

    assert receive()["result"] is None

    send("exit", {})

    assert server.wait(timeout=5) == 0

    print("Editor transcript passed")
finally:
    if server.poll() is None:
        server.kill()
        server.wait()
