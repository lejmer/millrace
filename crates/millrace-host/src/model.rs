//! An immutable source snapshot and its optionally bound simulation.
mod identity;

use crate::{Reply, fail};
use millrace_diagnostics::{DiagnosticOutcome, Issue};
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation},
};
use millrace_messages::{Locale, render};
use millrace_protocol::host::Document;
use millrace_source::{Encoding::Utf16, Position, SourceRevision, SourceSnapshot, SourceSpan};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Manifest {
    bytes: Vec<u8>,
    pub bindings: Vec<Value>,
}

impl Manifest {
    fn pack(value: Value) -> Reply<Self> {
        let bytes = serde_json::to_vec(&value).map_err(|_| fail("manifest"))?;
        let mut value = value;

        let bindings = value
            .get_mut("bindings")
            .and_then(Value::as_array_mut)
            .map(std::mem::take)
            .unwrap_or_default();

        Ok(Self { bytes, bindings })
    }
}

pub struct Revision {
    identities: std::collections::BTreeMap<String, String>,
    pub workspace: Workspace,
    pub module: String,
    pub simulation: Option<Arc<Simulation>>,
    pub manifest: Option<Arc<Manifest>>,
    pub site: SourceSpan,
    pub diagnostics: Vec<Value>,
}

pub fn location(w: &Workspace, span: SourceSpan) -> Value {
    let Some(source) = w.source(span.source().file) else {
        return Value::Null;
    };

    let pos = |offset| {
        source
            .position(offset, Utf16)
            .map(|p| json!({"line":p.line,"character":p.character}))
    };

    let r = span.range();

    json!({
        "file": span.source().file, "version": span.source().revision, "uri": source.origin(),
        "range": {"start":pos(r.start),"end":pos(r.end)}, "bytes":[r.start,r.end]
    })
}

pub fn diagnostic(w: &Workspace, d: &Issue) -> Value {
    localized_diagnostic(w, d, Locale::default())
}

pub fn localized_diagnostic(w: &Workspace, d: &Issue, locale: Locale) -> Value {
    let level = match d.kind.outcome() {
        DiagnosticOutcome::CompileTimeError => "compile",
        DiagnosticOutcome::RuntimeError => "runtime",
        DiagnosticOutcome::Warning => "warning",
        DiagnosticOutcome::OpenObligation => "open",
    };

    let related: Vec<_> = d.related.iter().map(|&s| location(w, s)).collect();

    json!({"code":d.kind.code(),"level":level,"message":render(d,locale),"site":location(w,d.span),"related":related})
}

impl Revision {
    pub fn build(revision: u32, files: Vec<Document>, manifest: Option<Value>) -> Reply<Self> {
        if files.is_empty() {
            return Err(fail("files"));
        }

        let mut w = Workspace::default();

        for (i, d) in files.into_iter().enumerate() {
            let source = SourceSnapshot::new(
                SourceRevision {
                    file: u32::try_from(i).map_err(|_| fail("files"))?,
                    revision,
                },
                d.uri.as_str(),
                d.text.as_str(),
            )
            .map_err(|_| fail("source"))?;

            w = w.update(source).map_err(|_| fail("source"))?;
        }

        w = w.with_standard_library(u32::MAX).map_err(|_| fail("library"))?;

        Self::compile(w, manifest.map(Manifest::pack).transpose()?.map(Arc::new))
    }

    fn compile(workspace: Workspace, manifest: Option<Arc<Manifest>>) -> Reply<Self> {
        let mut diagnostics = Vec::new();

        for (i, _) in workspace.files() {
            let bag = workspace.diagnostics(i, &|| false).unwrap();

            diagnostics.extend(bag.iter().map(|d| diagnostic(&workspace, d)));
        }

        if diagnostics.iter().any(|d| d["level"] == "compile") {
            return Err(json!({"code":"invalid_model","diagnostics":diagnostics}));
        }

        let module = workspace
            .index(&|| false)
            .unwrap()
            .module_for(0)
            .ok_or_else(|| fail("module"))?
            .to_owned();

        let site = workspace
            .parse(0, &|| false)
            .unwrap()
            .unwrap()
            .tree
            .roots()
            .next()
            .ok_or_else(|| fail("module"))?
            .significant_span();

        let simulation = if let Some(value) = &manifest {
            let job: Job = serde_json::from_slice(&value.bytes).map_err(|_| fail("manifest"))?;

            let sim = workspace
                .simulation(&module, job, site)
                .map_err(|d| json!({"code":"invalid_manifest","diagnostics":[diagnostic(&workspace,&d)]}))?;

            Some(Arc::new(sim))
        } else {
            None
        };

        Ok(Self {
            identities: Default::default(),
            workspace,
            module,
            simulation,
            manifest,
            site,
            diagnostics,
        })
    }

    pub fn edit(&self, revision: u32, id: &str, text: &str) -> Reply<Self> {
        let elements = self.workspace.elements();
        let mut matches = elements.iter().filter(|e| e.id == id);
        let element = matches.next().ok_or_else(|| fail("element"))?;

        if matches.next().is_some() {
            return Err(fail("ambiguous"));
        }

        let file = element.span.source().file;
        let old = self.workspace.source(file).unwrap();
        let mut updated = old.text().to_owned();

        updated.replace_range(element.span.range(), text);

        let source = SourceSnapshot::new(SourceRevision { file, revision }, old.origin(), updated.as_str())
            .map_err(|_| fail("source"))?;

        let w = self.workspace.update(source).map_err(|_| fail("source"))?;
        let mut next = Self::compile(w, self.manifest.clone())?;

        next.inherit(self, &Default::default())?;

        if !next.workspace.elements().iter().any(|e| e.id == id) {
            return Err(fail("identity"));
        }

        Ok(next)
    }

    pub fn source(&self, file: u32) -> Reply {
        let s = self.workspace.source(file).ok_or_else(|| fail("file"))?;

        Ok(json!({"uri":s.origin(),"text":s.text(),"version":s.revision().revision}))
    }

    pub fn locate(&self, file: u32, line: u32, character: u32) -> Reply {
        let (site, dest) = self
            .workspace
            .locate(file, Position { line, character })
            .ok_or_else(|| fail("definition"))?;

        Ok(json!({"use":location(&self.workspace,site),"definition":location(&self.workspace,dest)}))
    }

    fn elements(&self) -> Vec<Value> {
        let w = &self.workspace;
        let elements = w.elements();
        let keys: HashMap<_, _> = elements.iter().map(|e| (e.label, &e.id)).collect();
        let text = |span: SourceSpan| w.source_text(span);

        let nodes: Vec<_> = elements
            .iter()
            .map(|e| {
                let dependencies: Vec<_> = e.dependencies.iter().filter_map(|s| keys.get(s)).collect();

                json!({
                    "identity":self.identities.get(&e.id).unwrap_or(&e.id),
                    "id": e.id, "parent": e.parent, "name": e.name, "role": e.role,
                    "site": location(w,e.span), "type": e.ty.and_then(text), "text": text(e.span),
                    "dependencies": dependencies
                })
            })
            .collect();

        nodes
    }

    pub fn explain_binding(&self, value: &mut Value, binding: &Value) -> Reply<()> {
        let w = &self.workspace;
        let declaration = binding["declaration"].as_str().ok_or_else(|| fail("definition"))?;
        let index = w.index(&|| false).unwrap();
        let symbol = index.resolve(&self.module, declaration).ok_or_else(|| fail("definition"))?;
        let nodes = self.elements();

        let owner = nodes
            .iter()
            .find(|e| e["name"] == symbol.name.as_ref() && e["parent"] == symbol.module.as_ref())
            .ok_or_else(|| fail("definition"))?;

        let members = || nodes.iter().filter(|e| e["parent"] == owner["id"]);

        let outputs: Vec<_> = members()
            .filter(|e| e["role"] == "output" && binding["outputs"].as_array().is_some_and(|o| o.contains(&e["name"])))
            .collect();

        let catalogue: Vec<_> = members().filter(|e| e["role"] == "premise").collect();

        let referenced = catalogue
            .iter()
            .filter(|p| {
                std::iter::once(owner)
                    .chain(outputs.iter().copied())
                    .any(|e| e["dependencies"].as_array().is_some_and(|d| d.contains(&p["id"])))
            })
            .map(|p| &p["id"])
            .collect::<Vec<_>>();

        value["binding"] = binding.clone();
        value["definition"] = owner["id"].clone();
        value["catalogue"] = json!(catalogue);
        value["referenced_premises"] = json!(referenced);
        value["outputs"] = json!(outputs);

        if value.get("activation").is_some() {
            let ports = w
                .activation_ports(&self.module, declaration)
                .ok_or_else(|| fail("definition"))?;

            value["layout"] = json!(
                ports
                    .iter()
                    .map(|p| json!({"name":p.name,"first":p.first,"width":p.width,"site":location(w,p.site)}))
                    .collect::<Vec<_>>()
            );
        }

        Ok(())
    }

    pub fn inspect(&self) -> Value {
        let w = &self.workspace;
        let nodes = self.elements();

        let files: Vec<_> = w
            .authored_files()
            .map(|(i, s)| json!({"file":i,"uri":s.origin(),"version":s.revision().revision}))
            .collect();

        let plan = self.simulation.as_ref().map(|s| {
            let p = &s.plan;

            // Keep the inspection graph proportional to source complexity.
            // A template's range indexes the physical actor or inbox query.
            let (owners, inboxes) = p
                .families
                .as_ref()
                .map_or((&p.actor_ids, &p.route_ids), |f| (&f.actor_templates, &f.route_templates));

            let actors: Vec<_> = p
                .actors
                .iter()
                .zip(owners)
                .enumerate()
                .map(|(i, (name, id))| {
                    let mut node = json!({"name":name,"id":id.0});

                    if let Some(f) = &p.families {
                        node["slots"] = json!(f.actors.range(i as u32));
                        node["population"] = json!(f.domains.contains_key(&(i as u32)));
                    }

                    node
                })
                .collect();

            let links: Vec<_> = p
                .routes
                .iter()
                .zip(inboxes)
                .enumerate()
                .map(|(i, (r, id))| {
                    let mut edge = json!({
                        "id":id.0,"name":r.name,"source":owners[r.source as usize].0,
                        "recipient":owners[r.recipient as usize].0,"event":r.event,"fields":r.fields
                    });

                    if let Some(f) = &p.families {
                        edge["slots"] = json!(f.routes.range(i as u32));
                    }

                    edge
                })
                .collect();

            json!({
                "digest": p.digest, "kernel": p.kernel_revision, "revision": p.revision,
                "units":s.units, "scales":w.unit_scales(&s.units),
                "hz": p.hz, "start": p.start, "actors": actors, "links": links,
                "driver": p.realisation, "trace": p.trace, "first_period_end": s.first_period_end()
            })
        });

        let mut graph = json!({"module":self.module,"files":files,"diagnostics":self.diagnostics});

        graph["elements"] = Value::Array(nodes);
        graph["plan"] = plan.unwrap_or_default();

        graph["manifest"] = self
            .manifest
            .as_ref()
            .map(|m| serde_json::from_slice(&m.bytes).expect("validated manifest"))
            .unwrap_or_default();

        graph
    }
}
