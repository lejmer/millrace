//! Open buffers overlay the reachable files in each workspace folder.
//! A changed import graph is rebuilt from cached edges, never a directory scan.
use super::{range, send, update};
use millrace_frontend::{Workspace, imports::import_candidates};
use millrace_messages::{Locale, render};
use millrace_source::{SourceRevision, SourceSnapshot};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};
use url::Url;

fn local(uri: &str) -> Option<PathBuf> {
    let url = Url::parse(uri).ok()?;

    if url.scheme() != "file" || url.host_str().is_some() || url.query().is_some() || url.fragment().is_some() {
        return None;
    }

    url.to_file_path().ok()
}

fn key(uri: &str) -> String {
    local(uri)
        .and_then(|path| Url::from_file_path(path).ok())
        .map_or_else(|| uri.to_owned(), String::from)
}

/// Virtual library documents have a file suffix for language detection.
pub(super) fn document_uri(source: &SourceSnapshot) -> std::borrow::Cow<'_, str> {
    match source.origin().strip_prefix("millrace:") {
        Some(module) => format!("millrace:/{}.mr", module.replace('.', "/")).into(),
        None => source.origin().into(),
    }
}

#[derive(Default)]
pub(super) struct Projects {
    library: OnceLock<Workspace>,
    library_generation: Arc<()>,
    roots: Vec<PathBuf>,
    folders: BTreeMap<Option<PathBuf>, Project>,
}

impl Projects {
    pub fn initialize(&mut self, params: &Value) {
        self.roots = params["workspaceFolders"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| local(f["uri"].as_str()?))
            .collect();

        if self.roots.is_empty()
            && let Some(root) = params["rootUri"].as_str().and_then(local)
        {
            self.roots.push(root);
        }

        self.roots.sort_by_key(|root| std::cmp::Reverse(root.components().count()));
    }

    fn folder(&self, uri: &str) -> Option<PathBuf> {
        let path = local(uri)?;

        self.roots.iter().find(|r| path.starts_with(r)).cloned()
    }

    pub fn library_source(&self, uri: &str) -> Option<&SourceSnapshot> {
        self.library
            .get_or_init(Workspace::standard)
            .files()
            .find_map(|(_, source)| (document_uri(source) == uri).then_some(source))
    }

    pub fn snapshot(&self, uri: &str) -> Option<(Workspace, u32, Weak<()>)> {
        if uri.starts_with("millrace:") {
            let file = self.library_source(uri)?.revision().file;

            return Some((self.library.get()?.clone(), file, Arc::downgrade(&self.library_generation)));
        }

        let project = self.folders.get(&self.folder(uri))?;
        let file = project.files.get(&key(uri))?;

        file.open
            .then(|| (project.workspace.clone(), file.id, Arc::downgrade(&project.generation)))
    }

    pub fn change(&mut self, uri: &str, params: &Value, opening: bool, locale: Locale) -> io::Result<()> {
        if uri.starts_with("millrace:") {
            return Ok(());
        }

        let root = self.folder(uri);
        let id = key(uri);

        let project = self
            .folders
            .entry(root.clone())
            .or_insert_with(|| Project::new(root, self.library.get_or_init(Workspace::standard).clone()));

        let current = project.files.get(&id);

        if !opening && !current.is_some_and(|f| f.open) {
            return Ok(());
        }

        let Some(file) = current.map(|f| f.id).or_else(|| project.next.checked_add(1)) else {
            return Ok(());
        };

        let Some(source) = update(project.workspace.source(file), file, uri, params) else {
            return Ok(());
        };

        let previous = project.workspace.clone();

        if opening && current.is_some_and(|f| !f.open) {
            project.workspace = project.workspace.remove(file);
        }

        if let Ok(next) = project.workspace.update(source) {
            project.workspace = next;
            project.next = project.next.max(file);
            project.register(id, file, true);
            project.refresh(&previous, file, locale)?;
        }

        Ok(())
    }

    pub fn close(&mut self, uri: &str, locale: Locale) -> io::Result<()> {
        let root = self.folder(uri);

        let Some(project) = self.folders.get_mut(&root) else {
            return Ok(());
        };

        let id = key(uri);

        if !project.files.get(&id).is_some_and(|f| f.open) {
            return Ok(());
        }

        send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": { "uri": uri, "diagnostics": [] }
        }))?;

        let previous = project.workspace.clone();
        let file = project.discard(&id);

        if project.files.values().any(|f| f.open) {
            project.refresh(&previous, file, locale)?;
        } else {
            self.folders.remove(&root);
        }

        Ok(())
    }

    pub fn watched(&mut self, uri: &str, locale: Locale) -> io::Result<()> {
        let root = self.folder(uri);

        let Some(project) = self.folders.get_mut(&root) else {
            return Ok(());
        };

        let id = key(uri);

        if project.files.get(&id).is_some_and(|f| f.open) {
            return Ok(());
        }

        let previous = project.workspace.clone();

        let file = if project.files.contains_key(&id) {
            project.discard(&id)
        } else if project.missing.remove(&id) {
            0
        } else {
            return Ok(());
        };

        project.refresh(&previous, file, locale)
    }
}

struct Document {
    id: u32,
    open: bool,
    imports: Vec<String>,
}

struct Project {
    root: Option<PathBuf>,
    workspace: Workspace,
    generation: Arc<()>,
    files: BTreeMap<String, Document>,
    missing: BTreeSet<String>,
    next: u32,
}

impl Project {
    fn new(root: Option<PathBuf>, workspace: Workspace) -> Self {
        Self {
            root: root.and_then(|path| path.canonicalize().ok()),
            workspace,
            generation: Arc::new(()),
            files: BTreeMap::new(),
            missing: BTreeSet::new(),
            next: 0,
        }
    }

    fn register(&mut self, uri: String, id: u32, open: bool) {
        let mut imports = Vec::new();

        if self.root.is_some()
            && let Some(path) = local(&uri)
        {
            let parsed = self.workspace.parse(id, &|| false).unwrap().unwrap();

            imports = import_candidates(&path, &parsed.tree)
                .into_iter()
                .filter_map(|candidate| Url::from_file_path(candidate).ok().map(String::from))
                .collect();
        }

        self.missing.remove(&uri);
        self.files.insert(uri, Document { id, open, imports });
    }

    fn discard(&mut self, uri: &str) -> u32 {
        let file = self.files.remove(uri).unwrap().id;

        self.workspace = self.workspace.remove(file);

        file
    }

    fn load(&mut self, uri: &str) -> Option<u32> {
        let path = local(uri)?.canonicalize().ok()?;

        if !path.starts_with(self.root.as_ref()?) || !path.is_file() {
            return None;
        }

        let text = std::fs::read_to_string(path).ok()?;
        let file = self.next.checked_add(1)?;
        let source = SourceSnapshot::new(SourceRevision { file, revision: 0 }, uri, text.as_str()).ok()?;

        self.workspace = self.workspace.update(source).ok()?;
        self.next = file;
        self.register(uri.to_owned(), file, false);

        Some(file)
    }

    fn refresh(&mut self, previous: &Workspace, changed: u32, locale: Locale) -> io::Result<()> {
        // Outstanding requests may have read a dependency of any open file.
        self.generation = Arc::new(());

        let mut affected = if changed != 0 && previous.source(changed).is_some() {
            previous.dependents(changed)
        } else {
            BTreeSet::new()
        };

        let mut pending: Vec<_> = self
            .files
            .iter()
            .filter(|(_, file)| file.open)
            .map(|(uri, _)| uri.clone())
            .collect();

        let mut seen = BTreeSet::new();
        let mut loaded = Vec::new();

        affected.insert(changed);

        while let Some(uri) = pending.pop() {
            if !seen.insert(uri.clone()) || self.missing.contains(&uri) {
                continue;
            }

            if !self.files.contains_key(&uri) {
                let Some(id) = self.load(&uri) else {
                    self.missing.insert(uri);
                    continue;
                };

                loaded.push(id);
            }

            pending.extend(self.files[&uri].imports.iter().cloned());
        }

        self.missing.retain(|uri| seen.contains(uri));

        self.files.retain(|uri, file| {
            if seen.contains(uri) {
                return true;
            }

            affected.extend(previous.dependents(file.id));
            self.workspace = self.workspace.remove(file.id);

            false
        });

        if self.files.values().any(|file| file.open && !affected.contains(&file.id)) {
            for id in loaded.into_iter().chain([changed]) {
                affected.extend(self.workspace.dependents(id));
            }
        }

        for file in self.files.values().filter(|f| f.open && affected.contains(&f.id)) {
            self.publish(file.id, locale)?;
        }

        Ok(())
    }

    fn publish(&self, file: u32, locale: Locale) -> io::Result<()> {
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

                        let location = json!({
                            "uri": document_uri(document),
                            "range": range(document, span.range())
                        });

                        Some(json!({ "location": location, "message": render(d, locale) }))
                    })
                    .collect();

                json!({
                    "relatedInformation": related,
                    "range": range(source, d.span.range()),
                    "code": d.kind.code(),
                    "severity": severity,
                    "source": "millrace",
                    "data": { "version": source.revision().revision },
                    "message": render(d, locale)
                })
            })
            .collect();

        send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": source.origin(),
                "version": source.revision().revision,
                "diagnostics": reports
            }
        }))
    }
}
