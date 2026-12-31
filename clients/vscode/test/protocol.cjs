// Run from the repository root with the server and CLI executable paths.
const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const path = require("node:path");
const { fileURLToPath, pathToFileURL } = require("node:url");
const rpc = require("vscode-jsonrpc/node");
const { checkHighlighting } = require("./highlighting.cjs");

function position(text, index) {
    const lines = text.slice(0, index).split("\n");
    return { line: lines.length - 1, character: lines.at(-1).length };
}

function checkIssue(cli, file, text, received, code) {
    const checked = spawnSync(cli, ["check", file, "--quiet", "--diagnostic-format", "json"], {
        encoding: "utf8",
    });

    assert.equal(checked.error, undefined);
    const issue = checked.stderr.trim().split(/\r?\n/).map(line => JSON.parse(line)).find(d => d.code === code);
    const actual = received.find(d => d.code === code);
    assert.ok(issue && actual, JSON.stringify({ issue, received }));
    assert.equal(actual.severity, issue.severity === "warning" ? 2 : 1);

    const [start, end] = issue.primary.bytes.map(offset => {
        const prefix = Buffer.from(text).subarray(0, offset).toString();
        return position(prefix, prefix.length);
    });

    assert.deepEqual(actual.range, { start, end });
    assert.equal(actual.relatedInformation.length, issue.related.length);
}

async function exercise(connection, root, cli) {
    const latest = new Map();
    const send = (method, params) => connection.sendNotification(method, params);
    const request = (method, params) => connection.sendRequest(method, params);
    const uri = file => pathToFileURL(file).href.replace(/^file:\/\/\/([A-Z]):/, (_, drive) =>
        `file:///${drive.toLowerCase()}%3A`);
    const main = path.join(root, "sundvik", "experiments.mr");
    const doc = { textDocument: { uri: uri(main) } };
    const source = fs.readFileSync(main, "utf8");
    const site = { ...doc, position: position(source, source.indexOf("Sundvik")) };
    const flush = () => request("textDocument/documentSymbol", doc);
    const diagnostics = () => latest.get(uri(main)).diagnostics;

    connection.onNotification("textDocument/publishDiagnostics", report => latest.set(report.uri, report));
    let watcher;
    connection.onRequest("client/registerCapability", ({ registrations }) => {
        watcher = registrations.find(item => item.method === "workspace/didChangeWatchedFiles");
        return null;
    });
    connection.listen();

    const init = await request("initialize", {
        capabilities: { workspace: { didChangeWatchedFiles: { dynamicRegistration: true } } },
        workspaceFolders: [root, path.join(root, "other")].map(folder => ({
            name: path.basename(folder),
            uri: uri(folder),
        })),
    });

    assert.equal(init.serverInfo.name, "millrace-lsp");
    await send("initialized", {});
    await send("textDocument/didOpen", { textDocument: { ...doc.textDocument, version: 1, text: source } });
    assert.ok((await flush()).some(symbol => symbol.name === "Annual"));
    assert.deepEqual(watcher.registerOptions.watchers, [{ globPattern: "**/*.mr" }]);
    assert.deepEqual(diagnostics(), []);

    // Independent projects inside one IDE folder both declare contracts
    // and hypotheses. Their open overlays must stay in their own graphs.
    const siblings = [
        "north/north.mr",
        "north/hypotheses.mr",
        "sundvik/contracts.mr",
        "sundvik/hypotheses.mr",
        "sundvik/sundvik.mr",
        "sundvik/banking/bank.mr",
    ];

    for (const relative of siblings) {
        const file = path.join(root, relative);
        const text = fs.readFileSync(file, "utf8");

        await send("textDocument/didOpen", { textDocument: { uri: uri(file), version: 1, text } });
        await flush();
        assert.deepEqual(latest.get(uri(file)).diagnostics, [], relative);
        assert.deepEqual(diagnostics(), [], relative);
    }

    for (const relative of ["north/north.mr", "sundvik/banking/bank.mr"]) {
        const file = path.join(root, relative);
        const text = fs.readFileSync(file, "utf8");
        const definition = await request("textDocument/definition", {
            textDocument: { uri: uri(file) },
            position: position(text, text.indexOf("contracts")),
        });

        assert.equal(
            path.relative(root, fileURLToPath(definition.uri)),
            path.join(relative.split("/")[0], "contracts.mr"),
        );
    }

    // The header can arrive after didOpen. The new nested file must
    // resolve against the same unsaved project as the existing bank.
    const nested = { uri: uri(path.join(root, "sundvik", "banking", "draft.mr")) };
    await send("textDocument/didOpen", { textDocument: { ...nested, version: 1, text: "" } });
    await send("textDocument/didChange", {
        textDocument: { ...nested, version: 2 },
        contentChanges: [{ text: "module banking.draft;\n\nusing contracts;\n" }],
    });
    await flush();
    assert.deepEqual(latest.get(nested.uri).diagnostics, []);

    const contracts = path.join(root, "sundvik", "contracts.mr");
    const editContracts = async (version, text) => {
        await send("textDocument/didChange", {
            textDocument: { uri: uri(contracts), version },
            contentChanges: [{ text }],
        });
        await flush();
    };

    await editContracts(2, "module renamed;\n");
    assert.ok(latest.get(nested.uri).diagnostics.some(d => d.code === "MR-B002"));
    assert.ok(diagnostics().some(d => d.code === "MR-B002"));
    assert.deepEqual(latest.get(uri(path.join(root, "north", "north.mr"))).diagnostics, []);

    await editContracts(3, fs.readFileSync(contracts, "utf8"));
    assert.deepEqual(latest.get(nested.uri).diagnostics, []);
    assert.deepEqual(diagnostics(), []);
    await send("textDocument/didClose", { textDocument: nested });

    for (const relative of siblings.reverse()) {
        await send("textDocument/didClose", { textDocument: { uri: uri(path.join(root, relative)) } });
    }

    await flush();
    assert.deepEqual(diagnostics(), []);

    const target = await request("textDocument/definition", site);
    const provider = fileURLToPath(target.uri);
    const original = fs.readFileSync(provider, "utf8");
    const broken = original.replace("scenario Sundvik", "scenario Renamed");
    const overlay = { uri: uri(provider) };
    const hover = async () => (await request("textDocument/hover", site)).contents.value;
    assert.match(await hover(), /10,000 residents/);

    const revised = original.replace("10,000 residents", "ten thousand residents");
    await send("textDocument/didOpen", { textDocument: { ...overlay, version: 1, text: revised } });
    await flush();
    assert.match(await hover(), /ten thousand residents/);

    await send("textDocument/didClose", { textDocument: overlay });
    await flush();
    assert.match(await hover(), /10,000 residents/);

    const locations = await request("textDocument/references", { ...site, context: { includeDeclaration: true } });

    assert.ok(locations.some(loc => loc.uri === target.uri));
    assert.ok(locations.some(loc => loc.uri === uri(main)));
    assert.ok((await request("textDocument/references", { ...site, context: { includeDeclaration: false } }))
        .every(loc => loc.uri !== target.uri));

    const library = await request("textDocument/definition", {
        ...doc,
        position: position(source, source.indexOf("finance")),
    });

    assert.match(await request("millrace/library", { uri: library.uri }), /module std\.finance/);
    await assert.rejects(request("millrace/library", { uri: uri(main) }));
    const virtual = { textDocument: { uri: library.uri } };
    assert.ok(library.uri.endsWith(".mr"));
    assert.ok((await request("textDocument/documentSymbol", virtual)).length > 0);
    assert.ok((await request("textDocument/semanticTokens/full", virtual)).data.length > 0);

    await send("textDocument/didOpen", { textDocument: { ...overlay, version: 1, text: broken } });
    await flush();
    assert.ok(diagnostics().length, "unsaved provider takes precedence");

    const watch = type => send("workspace/didChangeWatchedFiles", { changes: [{ ...overlay, type }] });
    await watch(2);
    await flush();
    assert.ok(diagnostics().length, "disk watcher cannot replace the overlay");

    await send("textDocument/didClose", { textDocument: overlay });
    await flush();
    assert.deepEqual(diagnostics(), [], "closing restores the provider from disk");

    fs.unlinkSync(provider);
    await watch(3);
    await flush();
    assert.ok(diagnostics().some(d => d.code === "MR-B002"));

    fs.writeFileSync(provider, original);
    await watch(1);
    await flush();
    assert.deepEqual(diagnostics(), []);

    fs.writeFileSync(provider, broken);
    await watch(2);
    await flush();
    assert.ok(diagnostics().length);

    fs.writeFileSync(provider, original);
    await watch(2);
    await flush();
    assert.deepEqual(diagnostics(), []);

    const second = uri(path.join(root, "other", "sundvik.mr"));
    await send("textDocument/didOpen", { textDocument: { uri: second, version: 1, text: "module sundvik;" } });
    assert.ok(await request("textDocument/definition", site));
    assert.deepEqual(latest.get(second).diagnostics, []);
    assert.deepEqual(diagnostics(), []);

    for (const [file, code] of [
        ["examples/tour/storage.mr", "MR-B004"],
        ["docs/language/examples/rebalancing.mr", "MR-W001"],
    ]) {
        const copy = path.join(root, "other", path.basename(file));
        const text = "// Å 📈\r\n" + fs.readFileSync(file, "utf8").replace(/\r?\n/g, "\r\n");
        const changed = text.replace("lull_hours * shortfall", "shortfall");
        const textDocument = { uri: uri(copy) };
        fs.writeFileSync(copy, changed);
        await send("textDocument/didOpen", { textDocument: { ...textDocument, version: 1, text: changed } });
        await flush();
        checkIssue(cli, copy, changed, latest.get(uri(copy)).diagnostics, code);

        if (changed !== text) {
            await send("textDocument/didChange", {
                textDocument: { ...textDocument, version: 2 },
                contentChanges: [{ text }],
            });

            const hover = await request("textDocument/hover", {
                textDocument,
                position: position(text, text.indexOf("margin")),
            });

            assert.match(hover.contents.value, /rational\[storage\.MWh\]/);
            assert.deepEqual(latest.get(uri(copy)).diagnostics, []);

            const incomplete = text.replace("lull_hours * shortfall", "");
            await send("textDocument/didChange", {
                textDocument: { ...textDocument, version: 3 },
                contentChanges: [{ text: incomplete }],
            });

            const names = await request("textDocument/completion", {
                textDocument,
                position: position(incomplete, incomplete.indexOf("margin")),
            });

            assert.ok(names.some(item => item.label === "shortfall"), "completion during an edit");
        }
    }

    const slab = fs.readFileSync("examples/tour/conductivity.mr", "utf8");
    const textDocument = { uri: uri(path.join(root, "other", "conductivity.mr")) };
    await send("textDocument/didOpen", { textDocument: { ...textDocument, version: 1, text: slab } });
    const vector = await request("textDocument/hover", {
        textDocument,
        position: position(slab, slab.indexOf("fit[")),
    });
    assert.match(vector.contents.value, /vector<real, 2>/);

    await checkHighlighting(connection, init.capabilities.semanticTokensProvider.legend, root, uri);
    await request("shutdown", null);
    await send("exit", {});
}

async function main() {
    const [, , binary, cli] = process.argv;
    const root = fs.mkdtempSync(path.resolve("target/editor project "));
    const child = spawn(binary, [], { stdio: ["pipe", "pipe", "inherit"] });
    const connection = rpc.createMessageConnection(
        new rpc.StreamMessageReader(child.stdout),
        new rpc.StreamMessageWriter(child.stdin),
    );
    const timeout = setTimeout(() => {
        console.error("Language server timed out during the project transcript");
        process.exitCode = 1;
        child.kill();
    }, 60000);

    try {
        fs.cpSync("examples/sundvik", path.join(root, "sundvik"), { recursive: true });
        fs.cpSync("examples/north", path.join(root, "north"), { recursive: true });
        fs.mkdirSync(path.join(root, "other"));
        const exit = once(child, "exit");
        await exercise(connection, root, cli);
        assert.equal((await exit)[0], 0);
        console.log("Project transcript passed");
    } finally {
        clearTimeout(timeout);
        connection.dispose();
        child.kill();
        fs.rmSync(root, { recursive: true, force: true });
    }
}

main().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
