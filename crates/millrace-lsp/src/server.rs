mod highlight;
mod projects;

use crate::send;
use millrace_base::Cancellation;
use millrace_compilation::CancellationToken;
use millrace_frontend::{Workspace, format_tree};
use millrace_messages::Locale;
use millrace_source::{Encoding::Utf16, Position, SourceRevision, SourceSnapshot};
use millrace_syntax::{Kind, SyntaxTree};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;

type Response = Result<Value, (i64, &'static str)>;
type Job = Box<dyn FnOnce() -> io::Result<()> + Send>;

pub struct Server {
    host: Option<std::sync::Arc<std::sync::Mutex<millrace_host::Host>>>,
    projects: projects::Projects,
    locale: Locale,
    pending: BTreeMap<String, (CancellationToken, std::sync::Weak<()>)>,
    queue: Option<SyncSender<Job>>,
    worker: Option<thread::JoinHandle<io::Result<()>>>,
    shutdown: bool,
    register_watcher: bool,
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
            projects: projects::Projects::default(),
            locale: Locale::default(),
            pending: BTreeMap::new(),
            queue: Some(tx),
            worker: Some(worker),
            shutdown: false,
            register_watcher: false,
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

fn update(old: Option<&SourceSnapshot>, file: u64, uri: &str, p: &Value) -> Option<SourceSnapshot> {
    let d = &p["textDocument"];
    let revision = d["version"].as_u64()?;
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
        run: impl FnOnce(CancellationToken) -> Response + Send + 'static,
    ) -> io::Result<()> {
        let key = id.to_string();

        if self.pending.contains_key(&key) {
            return error(id, -32600, "Request ID already in use");
        }

        let request = id.clone();

        match self.enqueue(key, run, move |result| match result {
            Ok(value) => answer(&request, value),
            Err((code, message)) => error(&request, code, message),
        }) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => error(id, -32000, "Request queue full"),
            Err(TrySendError::Disconnected(_)) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    // Never block the reader behind work it may need to cancel.
    fn enqueue(
        &mut self,
        key: String,
        run: impl FnOnce(CancellationToken) -> Response + Send + 'static,
        reply: impl FnOnce(Response) -> io::Result<()> + Send + 'static,
    ) -> Result<(), TrySendError<Job>> {
        let token = CancellationToken::default();
        let owner = std::sync::Arc::new(());
        let pending = (token.clone(), std::sync::Arc::downgrade(&owner));

        let job: Job = Box::new(move || {
            let result = run(token);

            // The client may reuse its ID as soon as the response arrives,
            // even while this worker is still releasing the response buffers.
            drop(owner);

            reply(result)
        });

        self.queue.as_ref().unwrap().try_send(job)?;
        self.pending.insert(key, pending);

        Ok(())
    }

    pub fn handle(&mut self, m: Value) -> io::Result<bool> {
        let p = &m["params"];
        let id = &m["id"];
        let method = m["method"].as_str().unwrap_or("");
        let uri = p["textDocument"]["uri"].as_str().unwrap_or("");

        self.pending.retain(|_, (_, owner)| owner.strong_count() > 0);

        // A JSON-RPC response is never itself a request.
        if m.get("method").is_none() && (m.get("result").is_some() || m.get("error").is_some()) {
            if id == "millrace/watch" && !m["error"].is_null() {
                eprintln!("Client declined file watching: {}", m["error"]);
            }

            return Ok(true);
        }

        if self.shutdown && method != "exit" {
            if !id.is_null() {
                error(id, -32600, "Shutdown")?
            }

            return Ok(true);
        }

        match method {
            "millrace/openHost" if !id.is_null() && self.host.is_none() => {
                let (host, hello) = millrace_host::Host::open(None, usize::MAX, 256)?;

                self.host = Some(std::sync::Arc::new(std::sync::Mutex::new(host)));
                answer(id, hello)?;
            }
            "millrace/host" if !id.is_null() => {
                if let Some(host) = self.host.clone() {
                    let frame = serde_json::to_vec(p)?;

                    self.submit(id, move |token| {
                        let mut host = host.lock().map_err(|_| (-32603, "Host unavailable"))?;
                        let response = host.cancellable(&frame, token);

                        if response["error"]["code"] == "cancelled" {
                            Err((-32800, "Cancelled"))
                        } else {
                            Ok(response)
                        }
                    })?;
                } else {
                    error(id, -32600, "Host is closed")?;
                }
            }
            "initialize" => {
                self.projects.initialize(p);

                self.register_watcher =
                    p["capabilities"]["workspace"]["didChangeWatchedFiles"]["dynamicRegistration"] == true;

                self.locale = Locale::select(p["locale"].as_str().unwrap_or(""));

                answer(
                    id,
                    json!({
                        "serverInfo": {"name": "millrace-lsp", "version": env!("CARGO_PKG_VERSION")},
                        "capabilities": {
                            "hoverProvider": true,
                            "referencesProvider": true,
                            "textDocumentSync": { "openClose": true, "change": 2 },
                            "positionEncoding": "utf-16",
                            "experimental":{"millraceHost":1},
                            "definitionProvider": true,
                            "completionProvider": {},
                            "documentSymbolProvider": true,
                            "documentFormattingProvider": true,
                            "semanticTokensProvider": {
                                "legend": {
                                    "tokenTypes": highlight::LEGEND,
                                    "tokenModifiers": []
                                },
                                "full": true
                            }
                        }
                    }),
                )?
            }
            "initialized" if std::mem::take(&mut self.register_watcher) => {
                send(json!({
                    "jsonrpc": "2.0",
                    "id": "millrace/watch",
                    "method": "client/registerCapability",
                    "params": {
                        "registrations": [{
                            "id": "millrace-sources",
                            "method": "workspace/didChangeWatchedFiles",
                            "registerOptions": { "watchers": [{ "globPattern": "**/*.mr" }] }
                        }]
                    }
                }))?;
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
                self.projects.change(uri, p, method.ends_with("didOpen"), self.locale)?;
            }
            "textDocument/didClose" => self.projects.close(uri, self.locale)?,
            "workspace/didChangeWatchedFiles" => {
                for uri in p["changes"].as_array().into_iter().flatten().filter_map(|f| f["uri"].as_str()) {
                    self.projects.watched(uri, self.locale)?;
                }
            }
            "millrace/library" => {
                if let Some(doc) = self.projects.library_source(p["uri"].as_str().unwrap_or_default()) {
                    answer(id, json!(doc.text()))?;
                } else {
                    error(id, -32602, "Unknown library module")?;
                }
            }
            "textDocument/hover"
            | "textDocument/references"
            | "textDocument/documentSymbol"
            | "textDocument/semanticTokens/full"
            | "textDocument/definition"
            | "textDocument/completion"
            | "textDocument/formatting" => {
                let Some((snapshot, file, generation)) = self.projects.snapshot(uri) else {
                    error(id, -32602, "Document is closed")?;

                    return Ok(true);
                };

                let include_declaration = p["context"]["includeDeclaration"].as_bool().unwrap_or(false);
                let position = p["position"].clone();
                let method = method.to_string();

                self.submit(id, move |token| {
                    if generation.strong_count() == 0 {
                        return Err((-32801, "Content modified"));
                    }

                    let Ok(Some(parsed)) = snapshot.parse(file, &token) else {
                        return Err((-32800, "Cancelled"));
                    };

                    let result = if matches!(method.as_str(), "textDocument/definition" | "textDocument/completion" | "textDocument/hover" | "textDocument/references") {
                        let Some(at) = offset(parsed.tree.source(), &position) else {
                            return Err((-32602, "Invalid position"));
                        };

                        let Ok(index) = snapshot.index(&token) else {
                            return Err((-32800, "Cancelled"));
                        };

                        if method.ends_with("completion") {
                            Value::Array(
                                index
                                    .completion_declarations(&parsed.tree, at)
                                    .into_iter()
                                    .take_while(|_| !token.cancelled())
                                    .map(|(name, declaration)| {
                                        let mut item = json!({ "label": name });

                                        if let Some(text) = declaration.documentation() {
                                            item["documentation"] = json!({ "kind": "plaintext", "value": text });
                                        }

                                        item
                                    })
                                    .collect(),
                            )
                        } else if let Some(site) = parsed.tree.token_at(at)
                            && let Some(dest) = index.definition(site.span())
                            && snapshot.source_text(dest).is_some()
                            && let Some(source) = snapshot.source(dest.source().file)
                        {
                            if method.ends_with("hover") {
                                snapshot.hover(dest, &token).map_or(Value::Null, |label| json!({
                                    "contents": { "kind": "plaintext", "value": label },
                                    "range": range(parsed.tree.source(), site.range())
                                }))
                            } else if method.ends_with("references") {
                                let mut locations = Vec::new();

                                for span in index.references(dest, include_declaration, &token) {
                                    if let Some(document) = snapshot.source(span.source().file) {
                                        locations.push(json!({"uri": projects::document_uri(document), "range": range(document, span.range())}));
                                    }
                                }

                                Value::Array(locations)
                            } else {
                                json!({ "uri": projects::document_uri(source), "range": range(source, dest.range()) })
                            }
                        } else {
                            Value::Null
                        }
                    } else {
                        present(&snapshot, &parsed.tree, &method, &token)
                    };

                    if token.cancelled() {
                        Err((-32800, "Cancelled"))
                    } else if generation.strong_count() == 0 {
                        Err((-32801, "Content modified"))
                    } else {
                        Ok(result)
                    }
                })?;
            }
            _ if !id.is_null() => error(id, -32601, "Unknown method")?,
            _ => {}
        }

        Ok(true)
    }
}

fn present(snapshot: &Workspace, tree: &SyntaxTree, method: &str, c: &dyn Cancellation) -> Value {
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

    highlight::tokens(snapshot, tree, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_id_is_reusable_as_soon_as_the_reply_is_visible() {
        let mut server = Server::default();

        let (ready, wait) = sync_channel(0);

        let (finish, hold) = sync_channel(0);

        server
            .enqueue(
                "1".into(),
                |_| Ok(Value::Null),
                move |_| {
                    ready.send(()).unwrap();

                    let _ = hold.recv();

                    Ok(())
                },
            )
            .unwrap();

        wait.recv().unwrap();

        server
            .handle(json!({"method": "$/cancelRequest", "params": {"id": 1}}))
            .unwrap();

        assert!(server.pending.is_empty());

        finish.send(()).unwrap();
    }

    #[test]
    fn cancellation_reaches_the_admitted_job_when_the_queue_is_full() {
        let mut server = Server::default();

        let (sender, receiver) = sync_channel(1);

        server.queue = Some(sender);

        server
            .enqueue(
                "1".into(),
                |token| {
                    assert!(token.cancelled());

                    Ok(Value::Null)
                },
                |_| Ok(()),
            )
            .unwrap();

        let rejected = server.enqueue("2".into(), |_| panic!("rejected work executed"), |_| Ok(()));

        assert!(matches!(rejected, Err(TrySendError::Full(_))));
        assert_eq!(server.pending.len(), 1);
        server.handle(json!({"method":"$/cancelRequest","params":{"id":1}})).unwrap();
        receiver.recv().unwrap()().unwrap();

        assert!(receiver.try_recv().is_err());
    }
}
