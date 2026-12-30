mod library;

use millrace_base::{Cancellation, Cancelled, Directory};
use millrace_compilation::Query;
use millrace_parser::{Parsed, reparse};
use millrace_source::{SourceError, SourceSnapshot};
use std::sync::Arc;

type Cache<K, T> = Arc<std::sync::Mutex<std::collections::BTreeMap<K, Arc<Query<T>>>>>;
type StudyResult = Result<Arc<BoundStudy>, Issue>;

#[derive(Default, Clone)]
pub struct Workspace {
    files: Directory<Arc<Document>>,
    index: Arc<Query<WorkspaceIndex>>,
    pub(crate) procedures: Cache<String, crate::Procedures>,
    pub(crate) actors: Cache<millrace_symbols::Symbol, crate::dynamics::economy::ActorResult>,
    pub(crate) economies: Cache<millrace_symbols::Symbol, crate::dynamics::economy::EconomyResult>,
    studies: Cache<millrace_symbols::Symbol, StudyResult>,
    reports: Cache<u32, DiagnosticBag>,
    pub(crate) member_types:
        Cache<millrace_symbols::Symbol, std::collections::BTreeMap<String, millrace_symbols::Type>>,
}

struct WorkspaceIndex {
    symbols: Arc<millrace_binder::Index>,
    bundled: bool,
}

struct Document {
    library: Option<&'static library::Library>,
    source: SourceSnapshot,
    parsed: Query<Parsed>,
    base: std::sync::Mutex<Option<Arc<Parsed>>>,
    models: std::sync::Mutex<std::collections::BTreeMap<String, ModelQuery>>,
}

impl Workspace {
    pub fn index(&self, c: &dyn Cancellation) -> Result<Arc<millrace_binder::Index>, Cancelled> {
        Ok(self.workspace_index(c)?.symbols.clone())
    }

    fn workspace_index(&self, c: &dyn Cancellation) -> Result<Arc<WorkspaceIndex>, Cancelled> {
        self.index.get(c, |stop| {
            let mut trees = Vec::new();
            let mut authored = std::collections::BTreeSet::new();

            for (file, doc) in self.files.iter() {
                let p = self.parse(file, stop)?.unwrap();

                if doc.library.is_none()
                    && let Some(name) = library::standard_name(&p.tree)
                {
                    authored.insert(name);
                }

                if p.diagnostics.is_empty() {
                    trees.push(p.tree.clone())
                }
            }

            // Editors can open standard modules after the bundle is installed.
            // Keep the fallback in the snapshot for close/rename, but bind only
            // the authored copies (including real duplicates) while present.
            if !authored.is_empty() {
                trees.retain(|tree| {
                    let doc = self.files.get(tree.source().revision().file).unwrap();

                    doc.library.is_none_or(|module| !authored.contains(module.compiled.module))
                });
            }

            let mut index = millrace_binder::Index::build(trees, stop)?;

            // Only reuse cross-module checks for the exact shipped namespace.
            // Replacing, removing or augmenting any part invalidates that proof.
            let mut embedded = 0;

            for (file, doc) in self.files.iter() {
                if let Some(library) = doc.library {
                    embedded += 1;

                    if library.procedures == library::Procedures::Linked {
                        index.attach_library(file, &library.compiled);
                    }
                }
            }

            let bundled = authored.is_empty()
                && embedded == library::MODULES.len()
                && index.diagnostics.is_empty()
                && index
                    .modules
                    .keys()
                    .filter(|name| *name == "std" || name.starts_with("std."))
                    .count()
                    == embedded;

            Ok(WorkspaceIndex { symbols: Arc::new(index), bundled })
        })
    }

    pub fn dependents(&self, file: u32) -> std::collections::BTreeSet<u32> {
        self.index(&|| false).unwrap().dependents(file)
    }

    pub fn update(&self, source: SourceSnapshot) -> Result<Self, SourceError> {
        self.insert_document(source, None)
    }

    fn insert_document(
        &self,
        source: SourceSnapshot,
        library: Option<&'static library::Library>,
    ) -> Result<Self, SourceError> {
        let id = source.revision().file;
        let old = self.files.get(id);

        if old.is_some_and(|d| d.source.revision().revision >= source.revision().revision) {
            return Err(SourceError::StaleRevision);
        }

        let base = old.and_then(|d| d.parsed.cached());
        let mut next = self.clone();

        next.index = Arc::default();
        next.procedures = Arc::default();
        next.actors = Arc::default();
        next.economies = Arc::default();
        next.studies = Arc::default();
        next.reports = Arc::default();
        next.member_types = Arc::default();

        next.files.insert(
            id,
            Arc::new(Document {
                library,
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
        next.actors = Arc::default();
        next.economies = Arc::default();
        next.studies = Arc::default();
        next.reports = Arc::default();
        next.member_types = Arc::default();
        next.files.remove(id);

        next
    }

    pub fn source(&self, id: u32) -> Option<&SourceSnapshot> {
        Some(&self.files.get(id)?.source)
    }

    /// Resolve a byte range only against the exact snapshot it came from.
    pub fn source_text(&self, span: millrace_source::SourceSpan) -> Option<&str> {
        let file = self.source(span.source().file)?;

        if file.revision() != span.source() {
            return None;
        }

        file.text().get(span.range())
    }

    pub fn files(&self) -> impl Iterator<Item = (u32, &SourceSnapshot)> {
        self.files.iter().map(|(i, f)| (i, &f.source))
    }

    /// Authored documents for progress and inspection. Explicit standard modules still count.
    pub fn authored_files(&self) -> impl Iterator<Item = (u32, &SourceSnapshot)> {
        self.files
            .iter()
            .filter(|(_, doc)| doc.library.is_none())
            .map(|(i, f)| (i, &f.source))
    }

    pub fn is_embedded(&self, file: u32) -> bool {
        self.files.get(file).is_some_and(|doc| doc.library.is_some())
    }

    pub fn parse(&self, id: u32, c: &dyn Cancellation) -> Result<Option<Arc<Parsed>>, Cancelled> {
        self.files
            .get(id)
            .map(|d| {
                d.parsed.get(c, |stop| {
                    if let Some(parsed) = d.library.and_then(|m| m.parsed(d.source.clone())) {
                        return Ok(parsed);
                    }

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

pub fn bind_model(index: &millrace_binder::Index, module: &str, name: &str) -> Result<BoundModel, Issue> {
    millrace_binder::bind_model(index, module, name, crate::procedure::evaluate_group)
}

use millrace_diagnostics::{DiagnosticBag, Issue};
use std::sync::Weak;

type ModelResult = Result<BoundModel, Issue>;

struct ModelQuery {
    deps: Vec<Weak<Document>>,
    answer: Arc<Query<ModelResult>>,
}

impl Workspace {
    pub fn model(&self, module: &str, name: &str, c: &dyn Cancellation) -> Result<Option<Arc<ModelResult>>, Cancelled> {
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

                cache.insert(key, ModelQuery { deps, answer: answer.clone() });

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
        if self.source(file).is_none() {
            return Ok(DiagnosticBag::default());
        }

        let cache = self.reports.lock().unwrap().entry(file).or_default().clone();

        cache
            .get(c, |stop| self.collect_diagnostics(file, stop))
            .map(|bag| (*bag).clone())
    }

    fn collect_diagnostics(&self, file: u32, c: &dyn Cancellation) -> Result<DiagnosticBag, Cancelled> {
        let Some(parsed) = self.parse(file, c)? else {
            return Ok(DiagnosticBag::default());
        };

        if parsed.diagnostics.has_errors() {
            return Ok(parsed.diagnostics.clone());
        }

        let workspace = self.workspace_index(c)?;
        let index = workspace.symbols.clone();

        let mut errors: Vec<_> = index
            .diagnostics
            .iter()
            .filter(|d| d.span.source().file == file)
            .cloned()
            .collect();

        if errors.is_empty()
            && let Some(module) = index.module_for(file)
        {
            if index.precompiled(module) {
                return Ok(DiagnosticBag::default());
            }

            let validated = workspace.bundled
                && self
                    .files
                    .get(file)
                    .and_then(|doc| doc.library)
                    .is_some_and(|lib| lib.procedures == library::Procedures::Validated);

            if !validated && let Some(result) = self.procedures(module, c)? {
                match &*result {
                    Ok(checked) => {
                        errors.extend(checked.warnings.iter().filter(|e| e.span.source().file == file).cloned())
                    }
                    Err(e) if e.span.source().file == file => errors.push(e.clone()),
                    Err(e) => errors.push(e.clone().at_use(parsed.tree.roots().next().unwrap().significant_span())),
                }
            }

            use millrace_syntax::Kind as K;

            let backend = millrace_vm::BytecodeBackend { instruction_limit: 1_000_000 };

            for d in parsed.tree.roots().flat_map(|r| r.parts()).filter(|n| {
                matches!(
                    n.kind(),
                    K::Dataset
                        | K::Mapping
                        | K::Actor
                        | K::Scenario
                        | K::Model
                        | K::Mechanism
                        | K::Query
                        | K::Experiment
                        | K::Hypothesis
                )
            }) {
                c.check()?;

                let Some(id) = d.name() else {
                    continue;
                };

                if let Err(e) = millrace_binder::data::check(&index, module, d, crate::procedure::evaluate) {
                    errors.push(e);
                    continue;
                }

                if matches!(d.kind(), K::Dataset | K::Mapping) {
                    continue;
                }

                let result = if d.kind() == K::Actor {
                    self.actor(&index, index.resolve(module, id.text()).unwrap(), c)?
                        .as_ref()
                        .as_ref()
                        .map(|_| vec![])
                        .map_err(Clone::clone)
                } else if millrace_binder::deployment::form(d).is_some() {
                    self.check_deployment(&index, d).map(|_| vec![])
                } else if millrace_binder::series::scheduled(d) {
                    self.periodic(&index, module, d, c)?.map(|_| vec![])
                } else if d.kind() == K::Scenario {
                    if d.child(K::Owner).is_none() && d.child(K::Population).is_none() {
                        continue;
                    }

                    self.economy(module, id.text(), c)?
                        .unwrap()
                        .as_ref()
                        .as_ref()
                        .map(|_| vec![])
                        .map_err(Clone::clone)
                } else if d.kind() == K::Mechanism
                    || d.kind() == K::Model && crate::navigation::needs_activation(&index, module, d)
                {
                    crate::dynamics::check(&index, module, d).map(|_| vec![])
                } else if d.kind() == K::Model {
                    let Some(result) = self.model(module, id.text(), c)? else {
                        continue;
                    };

                    result.as_ref().as_ref().map_err(Clone::clone).and_then(|m| {
                        let roots: Vec<_> = m.outputs.values().map(|(r, _)| *r).collect();

                        if !roots.is_empty() {
                            let program = millrace_studies::ModelProgram::compile(m, &roots, id.span())?;

                            program.prepare_with_fixed(&backend, &millrace_studies::default_inputs(m)?)?;
                        }

                        Ok(vec![])
                    })
                } else {
                    let Some(result) = self.study(module, id.text(), c)? else {
                        continue;
                    };

                    result.and_then(|bound| millrace_studies::study::check(bound.model(), &bound.study, &backend))
                };

                match result {
                    Ok(warnings) => errors.extend(warnings),
                    Err(e) if e.span.source().file != file => errors.push(e.at_use(id.span())),
                    Err(e) => errors.push(e),
                }
            }
        }

        Ok(errors.into_iter().collect())
    }
}

pub struct BoundStudy {
    model: Arc<ModelResult>,
    pub study: millrace_model_ir::study::Study,
}

impl BoundStudy {
    pub fn model(&self) -> &BoundModel {
        self.model.as_ref().as_ref().expect("bound study")
    }
}

impl Workspace {
    // A derivation can also reference synthetic fixed inputs. They
    // have no user-facing port and must be resolved from the IR.
    pub fn study_literal(model: &BoundModel, id: millrace_core::InputId) -> Option<millrace_symbols::ScalarValue> {
        use millrace_model_ir::InputIr;
        use millrace_symbols::BindingSource;

        if let Some(InputIr::Direct(binding)) = model.ir.inputs.get(&id)
            && let BindingSource::Fixed(value) = binding.source
        {
            return Some(value);
        }

        None
    }

    /// Map a lowered expression to the original authored expression when available.
    pub fn expression_site(
        &self,
        model: &BoundModel,
        id: millrace_core::ExpressionId,
    ) -> Option<millrace_source::SourceSpan> {
        let origin = *model.origins.get(&id)?;
        let parsed = self.parse(origin.source().file, &|| false).ok()??;

        parsed.tree.expression_span(origin)
    }

    pub fn study(&self, module: &str, name: &str, c: &dyn Cancellation) -> Result<Option<StudyResult>, Cancelled> {
        let index = self.index(c)?;

        let Some(id) = index.resolve(module, name) else {
            return Ok(None);
        };

        let cache = self.studies.lock().unwrap().entry(id.clone()).or_default().clone();

        cache
            .get(c, |c| {
                let scope = match millrace_binder::study::expand(&index, id) {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };

                let model = self.model(&scope.model.module, &scope.model.name, c)?.expect("expanded model");

                let bound = match model.as_ref() {
                    Ok(m) => m,
                    Err(e) => return Ok(Err(e.clone())),
                };

                let result = scope.bind(&index, bound, crate::procedure::evaluate).and_then(|study| {
                    millrace_studies::study::check_information(bound, &study)?;

                    Ok(study)
                });

                c.check()?;

                Ok(result.map(|study| Arc::new(BoundStudy { model, study })))
            })
            .map(|v| Some((*v).clone()))
    }
}
