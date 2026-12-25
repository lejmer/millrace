use millrace_base::{Cancellation, Cancelled, Directory};
use millrace_compilation::Query;
use millrace_parser::{Parsed, reparse};
use millrace_source::{SourceError, SourceSnapshot};
use std::sync::Arc;
type ProcedureQueries =
    std::sync::Mutex<std::collections::BTreeMap<String, Arc<Query<crate::Procedures>>>>;
#[derive(Default, Clone)]
pub struct Workspace {
    files: Directory<Arc<Document>>,
    index: Arc<Query<millrace_binder::Index>>,
    pub(crate) procedures: Arc<ProcedureQueries>,
}
struct Document {
    source: SourceSnapshot,
    parsed: Query<Parsed>,
    base: std::sync::Mutex<Option<Arc<Parsed>>>,
    models: std::sync::Mutex<std::collections::BTreeMap<String, ModelQuery>>,
}
impl Workspace {
    pub fn index(&self, c: &dyn Cancellation) -> Result<Arc<millrace_binder::Index>, Cancelled> {
        self.index.get(c, |stop| {
            let mut trees = Vec::new();
            for (file, _) in self.files() {
                let p = self.parse(file, stop)?.unwrap();
                if p.diagnostics.is_empty() {
                    trees.push(p.tree.clone())
                }
            }
            millrace_binder::Index::build(trees, stop)
        })
    }
    pub fn update(&self, source: SourceSnapshot) -> Result<Self, SourceError> {
        let id = source.revision().file;
        let old = self.files.get(id);
        if old.is_some_and(|d| d.source.revision().revision >= source.revision().revision) {
            return Err(SourceError::StaleRevision);
        }
        let base = old.and_then(|d| d.parsed.cached());
        let mut next = self.clone();
        next.index = Arc::default();
        next.procedures = Arc::default();
        next.files.insert(
            id,
            Arc::new(Document {
                source,
                parsed: Query::default(),
                models: Default::default(),
                base: std::sync::Mutex::new(base),
            }),
        );
        Ok(next)
    }
    pub fn remove(&self, id: u32) -> Self {
        let mut next = self.clone();
        next.index = Arc::default();
        next.procedures = Arc::default();
        next.files.remove(id);
        next
    }
    pub fn source(&self, id: u32) -> Option<&SourceSnapshot> {
        Some(&self.files.get(id)?.source)
    }
    pub fn files(&self) -> impl Iterator<Item = (u32, &SourceSnapshot)> {
        self.files.iter().map(|(i, f)| (i, &f.source))
    }
    pub fn parse(&self, id: u32, c: &dyn Cancellation) -> Result<Option<Arc<Parsed>>, Cancelled> {
        self.files
            .get(id)
            .map(|d| {
                d.parsed.get(c, |stop| {
                    let mut base = d.base.lock().unwrap();
                    let parsed = reparse(d.source.clone(), base.as_deref(), stop)?;
                    base.take();
                    Ok(parsed)
                })
            })
            .transpose()
    }
}

use millrace_binder::BoundModel;
pub fn bind_model(
    index: &millrace_binder::Index,
    module: &str,
    name: &str,
) -> Result<BoundModel, Issue> {
    millrace_binder::bind_model(index, module, name, crate::procedure::evaluate)
}
use millrace_diagnostics::{DiagnosticBag, Issue};
use std::sync::Weak;
type ModelResult = Result<BoundModel, Issue>;
struct ModelQuery {
    deps: Vec<Weak<Document>>,
    answer: Arc<Query<ModelResult>>,
}
impl Workspace {
    pub fn standard() -> Self {
        let source = SourceSnapshot::new(
            millrace_source::SourceRevision {
                file: 0,
                revision: 0,
            },
            "millrace:std.finance",
            include_str!("../../../docs/language/examples/finance.mr"),
        )
        .unwrap();
        Self::default().update(source).unwrap()
    }
    pub fn model(
        &self,
        module: &str,
        name: &str,
        c: &dyn Cancellation,
    ) -> Result<Option<Arc<ModelResult>>, Cancelled> {
        let index = self.index(c)?;
        let Some(id) = index.resolve(module, name) else {
            return Ok(None);
        };
        let Some(node) = index.node(&id) else {
            return Ok(None);
        };
        if node.kind() != millrace_syntax::Kind::Model {
            return Ok(None);
        }
        let doc = self.files.get(node.span().source().file).unwrap();
        let mut visited = std::collections::BTreeSet::new();
        let mut stack = vec![id.module.as_ref()];
        let mut deps = vec![];
        while let Some(m) = stack.pop() {
            c.check()?;
            if !visited.insert(m) {
                continue;
            }
            let file = index.tree(m).unwrap().source().revision().file;
            deps.push(Arc::downgrade(self.files.get(file).unwrap()));
            stack.extend(index.modules[m].dependencies.iter().map(String::as_str));
        }
        let answer = {
            let mut cache = doc.models.lock().unwrap();
            let key = id.name.to_string();
            if let Some(old) = cache.get(&key)
                && old.deps.len() == deps.len()
                && old.deps.iter().zip(&deps).all(|(a, b)| a.ptr_eq(b))
            {
                old.answer.clone()
            } else {
                let answer = Arc::new(Query::default());
                cache.insert(
                    key,
                    ModelQuery {
                        deps,
                        answer: answer.clone(),
                    },
                );
                answer
            }
        };
        answer
            .get(c, |stop| {
                stop.check()?;
                Ok(bind_model(&index, &id.module, &id.name))
            })
            .map(Some)
    }
    pub fn diagnostics(&self, file: u32, c: &dyn Cancellation) -> Result<DiagnosticBag, Cancelled> {
        let Some(parsed) = self.parse(file, c)? else {
            return Ok(DiagnosticBag::default());
        };
        if parsed.diagnostics.has_errors() {
            return Ok(parsed.diagnostics.clone());
        }
        let index = self.index(c)?;
        let mut errors: Vec<_> = index
            .diagnostics
            .iter()
            .filter(|d| d.span.source().file == file)
            .cloned()
            .collect();
        if errors.is_empty()
            && let Some(module) = index
                .modules
                .keys()
                .find(|m| index.tree(m).unwrap().source().revision().file == file)
        {
            if let Some(result) = self.procedures(module, c)? {
                match &*result {
                    Ok(checked) => errors.extend(
                        checked
                            .warnings
                            .iter()
                            .filter(|e| e.span.source().file == file)
                            .cloned(),
                    ),
                    Err(e) if e.span.source().file == file => errors.push(e.clone()),
                    _ => {}
                }
            }
            for d in parsed
                .tree
                .roots()
                .filter_map(|n| n.child(millrace_syntax::Kind::Model))
            {
                if let Some(id) = d.name()
                    && let Some(result) = self.model(module, id.text(), c)?
                    && let Err(e) = &*result
                    && e.span.source().file == file
                {
                    errors.push(e.clone())
                }
            }
        }
        Ok(errors.into_iter().collect())
    }
}
