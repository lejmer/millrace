use crate::send;
use millrace_base::Cancellation;
use millrace_compilation::CancellationToken;
use millrace_frontend::{Workspace, format_tree};
use millrace_messages::{Locale, render};
use millrace_source::{Encoding::Utf16, Position, SourceRevision, SourceSnapshot};
use millrace_syntax::{Kind, SyntaxTree};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;

type Job = Box<dyn FnOnce() -> io::Result<()> + Send>;

pub struct Server {
    host: Option<std::sync::Arc<std::sync::Mutex<millrace_host::Host>>>,
    workspace: Workspace,
    ids: BTreeMap<String, u32>,
    next: u32,
    locale: Locale,
    pending: BTreeMap<String, (CancellationToken, std::sync::Weak<()>)>,
    queue: Option<SyncSender<Job>>,
    worker: Option<thread::JoinHandle<io::Result<()>>>,
    shutdown: bool,
}

impl Default for Server {
    fn default() -> Self {
        let (tx, rx) = sync_channel::<Job>(32);

        let worker = thread::spawn(move || {
            for job in rx {
                job()?
            }

            Ok(())
        });

        Self {
            host: None,
            workspace: Workspace::standard(),
            ids: BTreeMap::new(),
            next: 0,
            locale: Locale::default(),
            pending: BTreeMap::new(),
            queue: Some(tx),
            worker: Some(worker),
            shutdown: false,
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.queue.take();

        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

fn pos(s: &SourceSnapshot, i: usize) -> Value {
    let p = s.position(i, Utf16).expect("token boundary");

    json!({ "line": p.line, "character": p.character })
}

fn range(s: &SourceSnapshot, r: std::ops::Range<usize>) -> Value {
    json!({ "start": pos(s, r.start), "end": pos(s, r.end) })
}

fn offset(s: &SourceSnapshot, p: &Value) -> Option<usize> {
    s.offset(
        Position {
            line: p["line"].as_u64()?.try_into().ok()?,
            character: p["character"].as_u64()?.try_into().ok()?,
        },
        Utf16,
    )
}

fn update(old: Option<&SourceSnapshot>, file: u32, uri: &str, p: &Value) -> Option<SourceSnapshot> {
    let d = &p["textDocument"];
    let revision = d["version"].as_u64()?.try_into().ok()?;
    let make = |text: &str| SourceSnapshot::new(SourceRevision { file, revision }, uri, text).ok();

    if let Some(t) = d["text"].as_str() {
        return make(t);
    }

    let mut source = old?.clone();

    for change in p["contentChanges"].as_array()? {
        let added = change["text"].as_str()?;

        if let Some(r) = change.get("range") {
            let mut text = source.text().to_owned();
            let a = offset(&source, &r["start"])?;
            let b = offset(&source, &r["end"])?;

            text.get(a..b)?;
            text.replace_range(a..b, added);
            source = make(&text)?;
        } else {
            source = make(added)?
        }
    }

    Some(source)
}

fn answer(id: &Value, value: Value) -> io::Result<()> {
    send(json!({ "jsonrpc": "2.0", "id": id, "result": value }))
}

fn error(id: &Value, code: i64, msg: &str) -> io::Result<()> {
    send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } }))
}

impl Server {
    fn submit(
        &mut self,
        id: &Value,
        run: impl FnOnce(CancellationToken) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        let key = id.to_string();

        if self.pending.contains_key(&key) {
            return error(id, -32600, "Request ID already in use");
        }

        match self.enqueue(key, run) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => error(id, -32000, "Request queue full"),
            Err(TrySendError::Disconnected(_)) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    // Never block the reader behind work it may need to cancel. The pending
    // table retains a token only until the job finishes or is rejected.
    fn enqueue(
        &mut self,
        key: String,
        run: impl FnOnce(CancellationToken) -> io::Result<()> + Send + 'static,
    ) -> Result<(), TrySendError<Job>> {
        let token = CancellationToken::default();
        let owner = std::sync::Arc::new(());
        let pending = (token.clone(), std::sync::Arc::downgrade(&owner));

        let job: Job = Box::new(move || {
            let _owner = owner;

            run(token)
        });

        self.queue.as_ref().unwrap().try_send(job)?;
        self.pending.insert(key, pending);

        Ok(())
    }

    fn replace_document(&mut self, file: u32, next: Workspace) -> io::Result<()> {
        // Use both revisions. A renamed or removed module can lose its
        // incoming edges in the new graph, while new modules gain edges.
        let mut affected = self.workspace.dependents(file);

        affected.extend(next.dependents(file));
        self.workspace = next;

        for (uri, id) in &self.ids {
            if *id == file || affected.contains(id) {
                self.publish(uri, *id)?;
            }
        }

        Ok(())
    }

    fn publish(&self, uri: &str, file: u32) -> io::Result<()> {
        use millrace_diagnostics::DiagnosticOutcome;

        let source = self.workspace.source(file).expect("open document");
        let diagnostics = self.workspace.diagnostics(file, &|| false).unwrap();

        let reports: Vec<_> = diagnostics
            .iter()
            .map(|d| {
                let severity = match d.kind.outcome() {
                    DiagnosticOutcome::Warning => 2,
                    DiagnosticOutcome::OpenObligation => 3,
                    _ => 1,
                };

                let related: Vec<_> = d
                    .related
                    .iter()
                    .filter_map(|span| {
                        self.workspace.source_text(*span)?;

                        let document = self.workspace.source(span.source().file)?;

                        let (uri, _) = self.ids.iter().find(|(_, id)| **id == span.source().file)?;

                        let location = json!({
                            "uri": uri,
                            "range": range(document, span.range())
                        });

                        Some(json!({ "location": location, "message": render(d, self.locale) }))
                    })
                    .collect();

                json!({
                    "relatedInformation": related,
                    "range": range(source, d.span.range()),
                    "code": d.kind.code(),
                    "severity": severity,
                    "source": "millrace",
                    "message": render(d, self.locale)
                })
            })
            .collect();

        send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "version": source.revision().revision,
                "diagnostics": reports
            }
        }))
    }

    pub fn handle(&mut self, m: Value) -> io::Result<bool> {
        let p = &m["params"];
        let id = &m["id"];
        let method = m["method"].as_str().unwrap_or("");
        let uri = p["textDocument"]["uri"].as_str().unwrap_or("");

        self.pending.retain(|_, (_, owner)| owner.strong_count() > 0);

        if self.shutdown && method != "exit" {
            if !id.is_null() {
                error(id, -32600, "Shutdown")?
            }

            return Ok(true);
        }

        match method {
            "millrace/openHost" if !id.is_null() && self.host.is_none() => {
                let (host, hello) = millrace_host::Host::open(None, 64 << 20, 256)?;

                self.host = Some(std::sync::Arc::new(std::sync::Mutex::new(host)));
                answer(id, hello)?;
            }
            "millrace/host" if !id.is_null() => {
                if let Some(host) = self.host.clone() {
                    let frame = serde_json::to_vec(p)?;
                    let request_id = id.clone();

                    self.submit(id, move |token| {
                        let mut host = host.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
                        let response = host.cancellable(&frame, token);

                        if response["error"]["code"] == "cancelled" {
                            error(&request_id, -32800, "Cancelled")
                        } else {
                            answer(&request_id, response)
                        }
                    })?;
                } else {
                    error(id, -32600, "Host is closed")?;
                }
            }
            "initialize" => {
                self.locale = Locale::select(p["locale"].as_str().unwrap_or(""));

                answer(
                    id,
                    json!({
                        "capabilities": {
                            "textDocumentSync": { "openClose": true, "change": 2 },
                            "positionEncoding": "utf-16",
                            "experimental":{"millraceHost":1},
                            "definitionProvider": true,
                            "completionProvider": {},
                            "documentSymbolProvider": true,
                            "documentFormattingProvider": true,
                            "semanticTokensProvider": {
                                "legend": {
                                    "tokenTypes": ["keyword", "variable", "number", "string", "comment", "operator"],
                                    "tokenModifiers": []
                                },
                                "full": true
                            }
                        }
                    }),
                )?
            }
            "shutdown" => {
                self.shutdown = true;

                answer(id, Value::Null)?
            }
            "exit" => return Ok(false),
            "$/cancelRequest" => {
                if let Some((token, _)) = self.pending.get(&p["id"].to_string()) {
                    token.cancel()
                }
            }
            "textDocument/didOpen" | "textDocument/didChange" => {
                if method.ends_with("didChange") && !self.ids.contains_key(uri) {
                    return Ok(true);
                }

                let existing = self.ids.get(uri).copied();

                let Some(file) = existing.or_else(|| self.next.checked_add(1)) else {
                    return Ok(true);
                };

                if let Some(source) = update(self.workspace.source(file), file, uri, p)
                    && let Ok(next) = self.workspace.update(source)
                {
                    if existing.is_none() {
                        self.next = file;
                        self.ids.insert(uri.to_owned(), file);
                    }

                    self.replace_document(file, next)?;
                }
            }
            "textDocument/didClose" => {
                send(json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": { "uri": uri, "diagnostics": [] }
                }))?;

                if let Some(file) = self.ids.remove(uri) {
                    self.replace_document(file, self.workspace.remove(file))?;
                }
            }
            "textDocument/documentSymbol"
            | "textDocument/semanticTokens/full"
            | "textDocument/definition"
            | "textDocument/completion"
            | "textDocument/formatting" => {
                let Some(&file) = self.ids.get(uri) else {
                    error(id, -32602, "Document is closed")?;

                    return Ok(true);
                };

                let snapshot = self.workspace.clone();
                let position = p["position"].clone();
                let request = id.clone();
                let method = method.to_string();

                self.submit(id, move |token| {
                    let id = request;

                    let Ok(Some(parsed)) = snapshot.parse(file, &token) else {
                        return error(&id, -32800, "Cancelled");
                    };

                    let result = if method.ends_with("definition") || method.ends_with("completion") {
                        let Some(at) = offset(parsed.tree.source(), &position) else {
                            return error(&id, -32602, "Invalid position");
                        };

                        let Ok(index) = snapshot.index(&token) else {
                            return error(&id, -32800, "Cancelled");
                        };

                        if method.ends_with("completion") {
                            Value::Array(
                                index
                                    .completions(file, at)
                                    .into_iter()
                                    .map(|name| json!({ "label": name }))
                                    .collect(),
                            )
                        } else if let Some(dest) = parsed.tree.token_at(at).and_then(|n| index.definition(n.span()))
                            && snapshot.source_text(dest).is_some()
                            && let Some(source) = snapshot.source(dest.source().file)
                        {
                            json!({ "uri": source.origin(), "range": range(source, dest.range()) })
                        } else {
                            Value::Null
                        }
                    } else {
                        present(&parsed.tree, &method, &token)
                    };

                    if token.cancelled() {
                        error(&id, -32800, "Cancelled")
                    } else {
                        answer(&id, result)
                    }
                })?;
            }
            _ if !id.is_null() => error(id, -32601, "Unknown method")?,
            _ => {}
        }

        Ok(true)
    }
}

fn present(tree: &SyntaxTree, method: &str, c: &dyn Cancellation) -> Value {
    let source = tree.source();

    if method.ends_with("formatting") {
        let formatted = format_tree(tree);

        if formatted == source.text() {
            return json!([]);
        }

        return json!([{
            "range": range(source, 0..source.text().len()),
            "newText": formatted
        }]);
    }

    if method.ends_with("documentSymbol") {
        let mut symbols = vec![];

        for node in tree
            .roots()
            .filter(|n| n.kind() == Kind::Declaration)
            .flat_map(|r| r.parts().filter(|n| !n.kind().token()))
        {
            if c.cancelled() {
                break;
            }

            if let Some(name) = node.name() {
                let kind = match node.kind() {
                    Kind::Function | Kind::Predicate => 12,
                    Kind::Constant => 14,
                    Kind::Nominal | Kind::Event => 23,
                    _ => 5,
                };

                symbols.push(json!({
                    "name": name.text(),
                    "kind": kind,
                    "range": range(source, node.range()),
                    "selectionRange": range(source, name.range())
                }))
            }
        }

        return Value::Array(symbols);
    }

    let mut data = Vec::new();

    let (mut line, mut col) = (0, 0);

    for t in tree.tokens() {
        if c.cancelled() {
            break;
        }

        let k = match t.kind() {
            Kind::Keyword => 0,
            Kind::Identifier => 1,
            Kind::Integer | Kind::Decimal | Kind::Clock => 2,
            Kind::String => 3,
            Kind::Comment => 4,
            Kind::Symbol => 5,
            _ => continue,
        };

        let p = source.position(t.range().start, Utf16).unwrap();

        data.extend([
            p.line - line,
            if line == p.line {
                p.character - col
            } else {
                p.character
            },
            t.text().encode_utf16().count() as u32,
            k,
            0,
        ]);

        (line, col) = (p.line, p.character)
    }

    json!({ "data": data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_reaches_the_admitted_job_when_the_queue_is_full() {
        let mut server = Server::default();

        let (sender, receiver) = sync_channel(1);

        server.queue = Some(sender);

        server
            .submit(&json!(1), |token| {
                assert!(token.cancelled());

                Ok(())
            })
            .unwrap();

        let rejected = server.enqueue("2".into(), |_| panic!("rejected work executed"));

        assert!(matches!(rejected, Err(TrySendError::Full(_))));
        assert_eq!(server.pending.len(), 1);
        server.handle(json!({"method":"$/cancelRequest","params":{"id":1}})).unwrap();
        receiver.recv().unwrap()().unwrap();

        assert!(receiver.try_recv().is_err());
    }
}
