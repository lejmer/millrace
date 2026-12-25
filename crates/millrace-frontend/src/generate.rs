//! Project the selected source study into a reproducible single-study module.
//! Keep module-scoped scenarios intact so imported private names cannot leak.
use crate::Workspace;
use millrace_diagnostics::{Issue, IssueKind};
use millrace_source::{SourceRevision, SourceSnapshot, SourceSpan};
use millrace_syntax::Kind as K;
use std::ops::Range;

pub struct Generated {
    pub text: String,
    pub origins: Vec<Origin>,
}
pub struct Origin {
    pub bytes: Range<usize>,
    pub source: SourceSpan,
}
impl Workspace {
    pub fn emit_study(&self, module: &str, name: &str) -> Result<Generated, Issue> {
        let index = self.index(&|| false).unwrap();
        let tree = index.tree(module).expect("indexed module");
        let header = tree.roots().next().unwrap();
        let invalid = || Issue::new(header.span(), IssueKind::InvalidCall, name);
        let bound = self
            .study(module, name, &|| false)
            .unwrap()
            .ok_or_else(invalid)??;
        let site = bound.study.site;
        if site.source().file != tree.source().revision().file {
            return Err(invalid());
        }
        let mut text = String::new();
        let mut origins = vec![];
        for root in tree.roots() {
            if let Some(study) = root
                .parts()
                .find(|p| matches!(p.kind(), K::Experiment | K::Query | K::Hypothesis))
                && study.name().is_none_or(|id| id.span() != site)
            {
                continue;
            }
            let start = text.len();
            text.push_str(root.text());
            origins.push(Origin {
                bytes: start..text.len(),
                source: root.span(),
            });
        }
        if !text.ends_with('\n') {
            text.push('\n')
        }
        let prev = tree.source().revision();
        let rev = SourceRevision {
            file: prev.file,
            revision: prev.revision.checked_add(1).ok_or_else(invalid)?,
        };
        let next = self
            .update(SourceSnapshot::new(rev, "<generated>", text.as_str()).map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
        let parsed = next.parse(prev.file, &|| false).unwrap().unwrap();
        if parsed.diagnostics.has_errors()
            || next.index(&|| false).unwrap().diagnostics.has_errors()
        {
            return Err(invalid());
        }
        let other = next
            .study(module, name, &|| false)
            .unwrap()
            .ok_or_else(invalid)?
            .map_err(|_| invalid())?;
        if other.study.request != bound.study.request
            || other.study.model != bound.study.model
            || other.model().definitions != bound.model().definitions
            || other.model().ir.expressions != bound.model().ir.expressions
        {
            return Err(invalid());
        }
        Ok(Generated { text, origins })
    }
}
