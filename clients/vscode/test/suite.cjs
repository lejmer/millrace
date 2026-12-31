// The development extension is empty. All providers must come from the VSIX.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");

const { commands, languages, window, workspace } = vscode;
const run = commands.executeCommand;
const examples = path.resolve(__dirname, "../../../examples");

async function eventually(label, check) {
    for (let attempt = 0; attempt < 150; ++attempt) {
        if (await check()) {
            return;
        }

        await new Promise(resolve => setTimeout(resolve, 100));
    }

    assert.fail(label);
}

function at(doc, text) {
    const index = doc.getText().indexOf(text);
    assert.ok(index >= 0, text);
    return doc.positionAt(index);
}

async function exercise(folder) {
    const project = path.join(folder, "sundvik");
    fs.cpSync(path.join(examples, "sundvik"), project, { recursive: true });
    const main = await workspace.openTextDocument(path.join(project, "experiments.mr"));
    await window.showTextDocument(main);
    assert.equal(main.languageId, "millrace");

    const extension = vscode.extensions.getExtension("lejmer.millrace");
    assert.ok(extension);
    await extension.activate();

    const site = at(main, "Sundvik");
    const definition = () => run("vscode.executeDefinitionProvider", main.uri, site);
    const issues = () => languages.getDiagnostics(main.uri);
    const broken = () => issues().some(d => d.severity === vscode.DiagnosticSeverity.Error);
    const clean = () => issues().length === 0;
    const [target] = await definition();

    assert.ok(target, "follow Sundvik with only experiments.mr open");
    assert.equal(path.basename(target.uri.fsPath), "sundvik.mr");
    assert.deepEqual(issues(), []);

    const [scenario] = await run("vscode.executeHoverProvider", main.uri, site);
    assert.match(JSON.stringify(scenario.contents), /10,000 residents/);

    const suggestions = await run("vscode.executeCompletionItemProvider", main.uri, site);
    const sundvik = suggestions.items.find(item => item.label === "Sundvik");
    assert.match(JSON.stringify(sundvik.documentation), /10,000 residents/);

    const refs = await run("vscode.executeReferenceProvider", main.uri, site);
    assert.ok(refs.some(ref => ref.uri.toString() === main.uri.toString()));
    assert.ok(refs.some(ref => ref.uri.toString() === target.uri.toString()));

    const [library] = await run("vscode.executeDefinitionProvider", main.uri, at(main, "finance"));
    assert.equal(library.uri.scheme, "millrace");
    const finance = await workspace.openTextDocument(library.uri);
    assert.match(finance.getText(), /module std\.finance/);

    const provider = await workspace.openTextDocument(target.uri);
    const editor = await window.showTextDocument(provider);
    const original = provider.getText();
    assert.equal(provider.getText(target.range), "Sundvik");
    await editor.edit(builder => builder.replace(target.range, "Renamed"));
    await eventually("unsaved provider edit", broken);
    await run("millrace.restart");
    await eventually("restart with an unsaved overlay", broken);
    await run("undo");
    await eventually("undo provider edit", clean);
    assert.equal(provider.getText(), original);
    await run("workbench.action.closeActiveEditor");

    fs.writeFileSync(provider.uri.fsPath, original.replace("scenario Sundvik", "scenario Renamed"));
    await eventually("external provider edit", broken);
    fs.writeFileSync(provider.uri.fsPath, original);
    await eventually("external restore", clean);

    const storage = path.join(folder, "storage.mr");
    fs.copyFileSync(path.join(examples, "tour/storage.mr"), storage);
    const doc = await workspace.openTextDocument(storage);
    const grid = await window.showTextDocument(doc);
    const margin = at(doc, "margin");
    const [hover] = await run("vscode.executeHoverProvider", doc.uri, margin);
    assert.match(JSON.stringify(hover.contents), /MWh/);

    const symbols = await run("vscode.executeDocumentSymbolProvider", doc.uri);
    assert.ok(symbols.some(symbol => symbol.name === "Island"));
    const completions = await run("vscode.executeCompletionItemProvider", doc.uri, margin);
    assert.ok(completions.items.some(item => item.label === "shortfall"));
    const tokens = await run("vscode.provideDocumentSemanticTokens", doc.uri);
    assert.ok(tokens.data.length > 0);
    const edits = await run("vscode.executeFormatDocumentProvider", doc.uri, { tabSize: 4, insertSpaces: true });
    assert.ok(Array.isArray(edits));

    const factor = new vscode.Range(at(doc, "lull_hours *"), at(doc, "shortfall;"));
    await grid.edit(builder => builder.delete(factor));
    await eventually("unit mismatch", () => languages.getDiagnostics(doc.uri).some(d => d.code === "MR-B004"));
    await run("undo");
    await eventually("unit repair", () => languages.getDiagnostics(doc.uri).length === 0);
}

exports.run = async () => {
    const folder = workspace.workspaceFolders[0].uri.fsPath;

    try {
        await exercise(folder);
        fs.writeFileSync(path.join(folder, "../passed"), "OK");
    } catch (error) {
        fs.writeFileSync(path.join(folder, "../failed"), String(error.stack));
        throw error;
    }
};
