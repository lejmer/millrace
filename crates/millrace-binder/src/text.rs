//! Intern compile-time strings in the workspace index. No VM string values.
use crate::{
    Index,
    index::{issue, path},
};
use millrace_base::{Cancellation, Cancelled};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_symbols::Symbol;
use millrace_syntax::{Kind as K, SyntaxNode as Node};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Text = Arc<str>;

fn decode(n: Node<'_>) -> Result<Text, Issue> {
    let source = n
        .text()
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| issue(n, E::Domain))?;

    let mut decoded = String::with_capacity(source.len());
    let mut chars = source.chars();

    while let Some(c) = chars.next() {
        decoded.push(if c == '\\' {
            match chars.next() {
                Some('"') => '"',
                Some('\\') => '\\',
                Some('t') => '\t',
                Some('r') => '\r',
                Some('n') => '\n',
                _ => return Err(issue(n, E::Domain)),
            }
        } else {
            c
        });
    }

    Ok(decoded.into())
}

#[derive(Default)]
struct Folder {
    active: BTreeSet<Symbol>,
    pool: BTreeSet<Text>,
    values: BTreeMap<Symbol, Result<Text, Issue>>,
    bytes: usize,
}

impl Folder {
    fn fold(&mut self, index: &Index, id: Symbol, site: Node<'_>) -> Result<Text, Issue> {
        if let Some(result) = self.values.get(&id) {
            return result.clone();
        }

        let n = index
            .node(&id)
            .filter(|n| n.kind() == K::TextConstant)
            .ok_or_else(|| issue(site, E::TypeMismatch))?;

        if self.active.len() >= 128 {
            return Err(issue(n, E::ResourceLimit));
        }

        if !self.active.insert(id.clone()) {
            return Err(issue(site, E::Cycle).with_related(n.significant_span()));
        }

        let result = self.initializer(index, &id.module, n);

        self.active.remove(&id);
        self.values.insert(id, result.clone());

        result
    }

    fn initializer(&mut self, index: &Index, module: &str, n: Node<'_>) -> Result<Text, Issue> {
        let mut value = String::new();

        for part in n.parts().filter(|p| matches!(p.kind(), K::Path | K::String)) {
            let item = if part.kind() == K::String {
                decode(part)?
            } else {
                let key = index.resolve(module, &path(part)).ok_or_else(|| issue(part, E::Unknown))?;

                self.fold(index, key, part)?
            };

            if item.len() > (1 << 20) - value.len() {
                return Err(issue(part, E::ResourceLimit));
            }

            value.push_str(&item);
        }

        if let Some(text) = self.pool.get(value.as_str()) {
            return Ok(text.clone());
        }

        if value.len() > (64 << 20) - self.bytes {
            return Err(issue(n, E::ResourceLimit));
        }

        self.bytes += value.len();

        let text: Text = value.into();

        self.pool.insert(text.clone());

        Ok(text)
    }
}

impl Index {
    pub(crate) fn load_text(&mut self, errors: &mut Vec<Issue>, stop: &dyn Cancellation) -> Result<(), Cancelled> {
        let mut folder = Folder::default();

        for (module, scope) in &self.modules {
            for n in self
                .tree(module)
                .unwrap()
                .roots()
                .filter_map(crate::index::declaration)
                .filter(|n| n.kind() == K::TextConstant)
            {
                stop.check()?;

                if let Some(id) = n.name().and_then(|name| scope.visible.get(name.text()))
                    && !folder.values.contains_key(id)
                    && let Err(error) = folder.fold(self, id.clone(), n)
                {
                    errors.push(error);
                }
            }
        }

        self.text = folder.values.into_iter().filter_map(|(id, v)| Some((id, v.ok()?))).collect();

        Ok(())
    }

    /// Literal or named text at a metadata, provider or mapping site.
    pub fn text_value(&self, module: &str, n: Node<'_>) -> Result<Text, Issue> {
        match n.kind() {
            K::String => decode(n),
            K::Path => {
                let id = self.resolve(module, &path(n)).ok_or_else(|| issue(n, E::Unknown))?;

                self.text.get(&id).cloned().ok_or_else(|| issue(n, E::TypeMismatch))
            }
            _ => Err(issue(n, E::TypeMismatch)),
        }
    }
}
