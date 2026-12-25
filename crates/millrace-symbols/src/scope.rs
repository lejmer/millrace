//! Semantic names and scope tables. Syntax occurrences belong to the frontend.
use crate::Type;
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::sync::Arc;

/// A qualified declaration identity. An empty member identifies the module.
#[derive(Clone, Debug, Ord, PartialOrd, Eq, PartialEq)]
pub struct Symbol {
    pub module: Arc<str>,
    pub name: Arc<str>,
}
impl Symbol {
    pub fn module(m: impl Into<Arc<str>>) -> Self {
        Self {
            module: m.into(),
            name: "".into(),
        }
    }
    pub fn local(m: impl Into<Arc<str>>, name: impl Into<Arc<str>>) -> Self {
        Self {
            module: m.into(),
            name: name.into(),
        }
    }
    pub fn qualified(&self) -> String {
        if self.name.is_empty() {
            self.module.to_string()
        } else {
            format!("{}.{}", self.module, self.name)
        }
    }
}
#[derive(Default, Debug)]
pub struct Scope {
    pub visible: Map<String, Symbol>,
    pub exports: Map<String, Symbol>,
    pub ambiguous: Set<String>,
    pub dependencies: Set<String>,
}

pub type ModuleScopes = Map<String, Scope>;
pub type Parameters = Map<String, Type>;
pub type TypeInstances = Map<(Symbol, Vec<Type>), Type>;

#[cfg(test)]
mod tests {
    use super::{Scope, Symbol};
    #[test]
    fn public_and_private_routes_share_the_target() {
        let mut scope = Scope::default();
        let symbol = Symbol::local("finance.derivatives", "Option");
        scope.visible.insert("Option".into(), symbol.clone());
        scope.exports.insert("EquityOption".into(), symbol.clone());
        assert_eq!(scope.exports["EquityOption"], scope.visible["Option"]);
        assert!(!scope.exports.contains_key("Option"));
        assert_eq!(symbol.qualified(), "finance.derivatives.Option");
        assert_eq!(Symbol::module("finance").qualified(), "finance");
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LocalSymbol {
    pub slot: usize,
    pub mutable: bool,
}
pub type LocalScope = Map<String, LocalSymbol>;

/// Local name to demanded definition entry and its canonical type.
pub type MemberScope = Map<String, (usize, Type)>;

/// Visible local declarations during a forward walk of one function.
/// The caller provides occurrence IDs, so the symbol layer has no source
/// or syntax dependency. Shadowing is forbidden. Siblings may reuse names.
#[derive(Debug)]
pub struct LexicalScope<'a, S>(Map<&'a str, (std::ops::Range<usize>, S)>);
impl<S> Default for LexicalScope<'_, S> {
    fn default() -> Self {
        Self(Map::new())
    }
}
impl<'a, S> LexicalScope<'a, S> {
    pub fn declare(&mut self, name: &'a str, visible: std::ops::Range<usize>, declaration: S) {
        self.0.insert(name, (visible, declaration));
    }
    pub fn lookup(&self, name: &str, at: usize) -> Option<&S> {
        self.0
            .get(name)
            .filter(|(range, _)| range.contains(&at))
            .map(|(_, s)| s)
    }
    pub fn names_at(&self, at: usize) -> impl Iterator<Item = &'a str> + '_ {
        self.0
            .iter()
            .filter_map(move |(&name, (range, _))| range.contains(&at).then_some(name))
    }
}
