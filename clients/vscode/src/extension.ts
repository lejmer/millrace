import * as vscode from "vscode";
import { LanguageClient } from "vscode-languageclient/node";

let client: LanguageClient | undefined;

export async function activate(context: vscode.ExtensionContext) {
    const log = vscode.window.createOutputChannel("Millrace");
    const watcher = vscode.workspace.createFileSystemWatcher("**/*.mr");
    const binary = process.platform === "win32" ? "millrace-lsp.exe" : "millrace-lsp";
    const command = context.asAbsolutePath(`dist/${binary}`);

    const server = new LanguageClient("millrace", "Millrace", { command }, {
        documentSelector: ["file", "untitled", "millrace"].map(scheme => ({ scheme, language: "millrace" })),
        outputChannel: log,
        synchronize: { fileEvents: watcher },
        middleware: {
            // The language client converts push diagnostics individually and
            // discards the envelope version. The server repeats it in data.
            handleDiagnostics(uri, diagnostics, next) {
                const first = diagnostics[0] as (vscode.Diagnostic & { data?: { version: number } }) | undefined;
                const current = vscode.workspace.textDocuments.find(doc => doc.uri.toString() === uri.toString());

                if (!first || first.data?.version === current?.version) {
                    next(uri, diagnostics);
                }
            },
            async provideDocumentFormattingEdits(document, options, token, next) {
                const version = document.version;
                const edits = await next(document, options, token);
                return token.isCancellationRequested || version !== document.version ? [] : edits;
            },
        },
    });

    client = server;

    async function start() {
        try {
            log.appendLine(`Starting ${command}`);

            if (server.isRunning()) {
                await server.restart();
            } else {
                await server.start();
            }

            const info = server.initializeResult?.serverInfo;

            if (info?.name !== "millrace-lsp" || info.version !== context.extension.packageJSON.version) {
                await server.stop();
                throw new Error("The bundled server and extension versions differ.");
            }

            log.appendLine(`Ready · Millrace ${info.version}`);
        } catch (error) {
            log.appendLine(String(error));

            const choice = await vscode.window.showErrorMessage(
                "Millrace could not start. Reinstall the VSIX for this platform and restart the language server.",
                "Show Log",
            );

            if (choice) {
                log.show();
            }
        }
    }

    context.subscriptions.push(
        log,
        watcher,
        vscode.commands.registerCommand("millrace.restart", start),
        vscode.commands.registerCommand("millrace.log", () => log.show()),
        vscode.workspace.onDidChangeWorkspaceFolders(start),
        vscode.workspace.registerTextDocumentContentProvider("millrace", {
            provideTextDocumentContent(uri, token) {
                return server.sendRequest<string>("millrace/library", { uri: uri.toString() }, token);
            },
        }),
    );

    await start();
}

export async function deactivate() {
    await client?.dispose();
}
