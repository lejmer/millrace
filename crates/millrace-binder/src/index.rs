mod members;

use millrace_base::{Cancellation, Cancelled};
use millrace_diagnostics::{DiagnosticBag, Issue, IssueKind as E};
use millrace_source::SourceSpan;
use millrace_syntax::{Kind as K, SyntaxNode as Node, SyntaxTree, TokenKind as Token};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::sync::Arc;

use millrace_symbols::known::is_builtin_type;
use millrace_symbols::{LexicalScope, ModuleScopes, Scope, Symbol};

/// Visit declarations in source order. The initializer cannot see its let,
/// and the loop variable is visible only in the body.
fn locals<'a>(
    block: Node<'a>,
    until: usize,
    mut link: impl FnMut(Node<'a>, SourceSpan),
) -> LexicalScope<'a, SourceSpan> {
    let mut scope = LexicalScope::default();
    let mut ends = vec![];

    for n in block.descendants().take_while(|n| n.range().start <= until) {
        let start = n.range().start;

        while ends.last().is_some_and(|&end| end <= start) {
            ends.pop();
        }

        match n.kind() {
            K::Block => ends.push(n.range().end),
            K::Let | K::Loop => {
                let Some(id) = n.name() else {
                    continue;
                };

                let visible = if n.kind() == K::Loop {
                    let Some(body) = n.child(K::Block) else {
                        continue;
                    };

                    body.range()
                } else {
                    n.range().end..ends.last().copied().unwrap_or(n.range().end)
                };

                scope.declare(id.text(), visible, id.span());
                link(id, id.span());
            }
            K::Postfix | K::Assign => {
                if let Some(id) = n.parts().next().filter(|i| i.kind() == K::Identifier)
                    && let Some(&target) = scope.lookup(id.text(), id.range().start)
                {
                    link(id, target);
                }
            }
            _ => {}
        }
    }

    scope
}

type MethodTable = Map<Arc<str>, (Symbol, usize, usize)>;

#[derive(Default, Debug)]
pub struct Index {
    pub(crate) text: Map<Symbol, Arc<str>>,
    pub(crate) library: Map<String, &'static crate::routine::CompiledModule>,
    pub modules: ModuleScopes,
    reverse: Map<String, Vec<String>>,
    declarations: Map<String, Map<Arc<str>, usize>>,
    methods: Map<Arc<str>, MethodTable>,
    pub diagnostics: DiagnosticBag,
    trees: Map<String, SyntaxTree>,
    links: Map<SourceSpan, SourceSpan>,
}

pub(crate) fn path(n: Node<'_>) -> String {
    n.significant().map(|t| t.text()).collect()
}

pub(crate) fn declaration(n: Node<'_>) -> Option<Node<'_>> {
    n.parts().find(|t| !t.kind().token())
}

fn exported(n: Node<'_>) -> bool {
    n.parts().next().is_some_and(|t| t.token_kind() == Some(Token::Export))
}

pub(crate) fn issue(n: Node<'_>, k: E) -> Issue {
    Issue::source(n.significant_span(), k, n.trimmed())
}

impl Index {
    pub fn build(trees: impl IntoIterator<Item = SyntaxTree>, stop: &dyn Cancellation) -> Result<Self, Cancelled> {
        let mut this = Self::default();
        let mut errors = vec![];

        for tree in trees {
            stop.check()?;

            let Some(header) = tree.roots().next().and_then(|n| n.child(K::Path)) else {
                continue;
            };

            let name = path(header);

            if let Some(old) = this.trees.get(&name) {
                errors.push(issue(header, E::Duplicate).with_related(old.roots().next().unwrap().span()));
                continue;
            }

            this.trees.insert(name, tree);
        }

        let mut pending = Map::new();
        let mut clients: Map<String, Vec<String>> = Map::new();

        for (m, t) in &this.trees {
            let mut scope = Scope::default();
            let ordinals = this.declarations.entry(m.clone()).or_default();
            let module: Arc<str> = m.as_str().into();
            let mut names = Set::new();

            for (i, n) in t.roots().enumerate() {
                stop.check()?;

                if n.kind() == K::Import {
                    let Some(p) = n.child(K::Path) else {
                        continue;
                    };

                    let full = path(p);
                    let mut found = false;

                    for prefix in prefixes(&full) {
                        if this.trees.contains_key(prefix) {
                            scope.dependencies.insert(prefix.to_owned());

                            found = true
                        }
                    }

                    if !found {
                        errors.push(issue(p, E::Unknown))
                    }

                    if !names.insert(path(n)) {
                        errors.push(issue(p, E::Duplicate))
                    }
                } else if n.kind() == K::Declaration
                    && let Some(d) = declaration(n)
                    && let Some(id) = d.name()
                {
                    let name = id.text();
                    let sym = Symbol::local(module.clone(), name);

                    if let Some(&j) = ordinals.get(name) {
                        let prev = t.roots().nth(j).unwrap();

                        errors.push(issue(id, E::Duplicate).with_related(prev.span()));
                        continue;
                    }

                    ordinals.insert(sym.name.clone(), i);

                    if d.kind() == K::Nominal {
                        for (offset, method) in n.descendants().enumerate().filter(|(_, p)| p.kind() == K::Method) {
                            if let Some(label) = method.name() {
                                let key = Symbol::local(module.clone(), format!("{name}.{}", label.text()));
                                let members = this.methods.entry(sym.qualified().into()).or_default();

                                members.insert(label.text().into(), (key, i, offset));
                            }
                        }
                    }

                    scope.visible.insert(name.into(), sym.clone());

                    if exported(n) {
                        scope.exports.insert(name.into(), sym);
                    }
                }
            }

            for d in &scope.dependencies {
                clients.entry(d.clone()).or_default().push(m.clone())
            }

            pending.insert(m.clone(), scope.dependencies.len());
            this.modules.insert(m.clone(), scope);
        }

        let mut ready: Vec<_> = pending
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(m, _)| m.clone())
            .collect();

        while let Some(m) = ready.pop() {
            stop.check()?;
            pending.remove(&m);
            this.imports(&m, &mut errors);
            this.aliases(&m, &mut errors);

            for name in clients.get(&m).into_iter().flatten() {
                let count = pending.get_mut(name).unwrap();

                *count -= 1;

                if *count == 0 {
                    ready.push(name.clone())
                }
            }
        }

        for m in pending.keys() {
            errors.push(issue(this.trees[m].roots().next().unwrap(), E::Cycle))
        }

        this.reverse = clients;
        this.load_text(&mut errors, stop)?;
        this.local_links(&mut errors, stop)?;
        this.diagnostics = errors.into_iter().collect();

        Ok(this)
    }

    pub fn dependents(&self, file: u64) -> Set<u64> {
        let mut files = Set::new();

        let Some((module, _)) = self.trees.iter().find(|(_, t)| t.source().revision().file == file) else {
            return files;
        };

        let mut pending = vec![module];

        // Discover implicit prelude consumers only on a provider edit.
        let (provider, status) = millrace_symbols::known::names::EVIDENCE_STATUS.rsplit_once('.').unwrap();

        if module == provider {
            pending.extend(
                self.trees
                    .iter()
                    .filter(|(_, t)| t.source().text().contains(status))
                    .map(|(m, _)| m),
            );
        }

        while let Some(m) = pending.pop() {
            if !files.insert(self.trees[m].source().revision().file) {
                continue;
            }

            pending.extend(self.reverse.get(m).into_iter().flatten());
        }

        // A rejected module has no import edge. Its duplicate diagnostic
        // still depends on the declaration that currently owns the name.
        for issue in self.diagnostics.iter() {
            if issue.kind == E::Duplicate && issue.related.iter().any(|span| span.source().file == file) {
                files.insert(issue.span.source().file);
            }
        }

        files.remove(&file);

        files
    }

    pub fn module_for(&self, file: u64) -> Option<&str> {
        self.trees
            .iter()
            .find(|(_, t)| t.source().revision().file == file)
            .map(|(name, _)| name.as_str())
    }

    pub fn tree(&self, m: &str) -> Option<&SyntaxTree> {
        self.trees.get(m)
    }

    pub fn node(&self, id: &Symbol) -> Option<Node<'_>> {
        let t = self.tree(&id.module)?;

        if id.name.is_empty() {
            return t.roots().next();
        }

        if let Some((owner, label)) = id.name.rsplit_once('.') {
            let key = format!("{}.{}", id.module, owner);

            let (_, root, offset) = self.methods.get(key.as_str())?.get(label)?;

            return t.roots().nth(*root)?.descendants().nth(*offset);
        }

        declaration(t.roots().nth(*self.declarations.get(&*id.module)?.get(&id.name)?)?)
    }

    pub(crate) fn method(&self, owner: &str, label: &str) -> Option<&Symbol> {
        self.methods.get(owner)?.get(label).map(|(symbol, ..)| symbol)
    }

    pub fn resolve(&self, m: &str, s: &str) -> Option<Symbol> {
        let scope = self.modules.get(m)?;

        for p in prefixes(s) {
            if scope.ambiguous.contains(p) {
                return None;
            }

            if let Some(v) = scope.visible.get(p) {
                return self.follow(v.clone(), &s[p.len()..]);
            }
        }

        // A prelude identity resolves to the same declaration as an
        // explicit import. Ordinary declarations and ambiguities win.
        let (provider, status) = millrace_symbols::known::names::EVIDENCE_STATUS.rsplit_once('.')?;

        if s == status {
            return self.modules.get(provider)?.exports.get(s).cloned();
        }

        None
    }

    fn follow(&self, mut v: Symbol, tail: &str) -> Option<Symbol> {
        for part in tail.split('.').filter(|p| !p.is_empty()) {
            if !v.name.is_empty() {
                return None;
            }

            v = self.modules.get(&*v.module)?.exports.get(part)?.clone();
        }

        Some(v)
    }

    fn import_link(&mut self, site: Node<'_>, symbol: &Symbol) {
        let last = |path: Node<'_>| path.parts().filter(|n| n.kind() == K::Identifier).last().map(|n| n.span());

        let Some(declaration) = self.node(symbol) else {
            return;
        };

        let target = if symbol.name.is_empty() {
            declaration.child(K::Path).and_then(last)
        } else {
            declaration.name().map(|n| n.span())
        };

        if let Some(target) = target {
            self.links.insert(last(site).unwrap_or_else(|| site.span()), target);
            self.links.insert(target, target);
        }
    }

    fn imports(&mut self, m: &str, errors: &mut Vec<Issue>) {
        let tree = self.trees[m].clone();

        for imp in tree.roots().filter(|n| n.kind() == K::Import) {
            let Some(p) = imp.child(K::Path) else {
                continue;
            };

            let full = path(p);
            let public = exported(imp);

            let targets: Set<_> = prefixes(&full)
                .filter(|pre| self.modules.contains_key(*pre))
                .filter_map(|pre| self.follow(Symbol::module(pre), &full[pre.len()..]))
                .collect();

            if targets.len() != 1 {
                errors.push(issue(
                    p,
                    if targets.is_empty() {
                        E::Unknown
                    } else {
                        E::Ambiguous
                    },
                ));

                continue;
            }

            let id = targets.into_iter().next().unwrap();

            self.import_link(p, &id);

            let mut routes = Vec::new();

            if let Some(sel) = imp.child(K::Selection) {
                let mut seen = Set::new();

                for n in sel.parts().filter(|n| n.kind() == K::Identifier) {
                    if !seen.insert(n.text()) {
                        errors.push(issue(n, E::Duplicate));
                        continue;
                    }

                    if let Some(v) = self.follow(id.clone(), n.text()) {
                        self.import_link(n, &v);
                        routes.push((format!("{full}.{}", n.text()), v, false));
                    } else {
                        errors.push(issue(n, E::Inaccessible))
                    }
                }
            } else {
                if id.name.is_empty() {
                    for (k, v) in &self.modules[&*id.module].exports {
                        routes.push((format!("{full}.{k}"), v.clone(), false))
                    }
                }

                routes.push((full.clone(), id.clone(), id.name.is_empty()));
            }

            let scope = self.modules.get_mut(m).unwrap();

            for (qualified, sym, namespace) in routes {
                let short = qualified.rsplit('.').next().unwrap().to_string();

                if self.declarations[m].contains_key(&*short) && (!namespace || short == qualified) {
                    errors.push(issue(p, E::Duplicate));
                    continue;
                }

                if short != qualified {
                    scope.visible.insert(qualified.clone(), sym.clone());
                }

                if (!namespace || short == qualified)
                    && scope.visible.insert(short.clone(), sym.clone()).is_some_and(|old| old != sym)
                {
                    scope.ambiguous.insert(short.clone());
                }

                if public && scope.exports.insert(short, sym.clone()).is_some_and(|old| old != sym) {
                    errors.push(issue(p, E::Ambiguous))
                }
            }
        }
    }

    fn aliases(&mut self, m: &str, errors: &mut Vec<Issue>) {
        let tree = self.trees[m].clone();
        let mut links = Map::new();

        for n in tree.roots().filter_map(declaration).filter(|n| n.kind() == K::Alias) {
            let Some(id) = n.name() else {
                continue;
            };

            let Some(ty) = n.child(K::Type) else {
                continue;
            };

            let Some(p) = ty.child(K::Path) else {
                continue;
            };

            let word = path(p);

            let Some(sym) = self.resolve(m, &word) else {
                if !is_builtin_type(&word) && n.child(K::GenericList).is_none() {
                    errors.push(issue(p, E::Unknown))
                }

                continue;
            };

            let bare = ty.parts().count() == 1 && n.child(K::GenericList).is_none();

            if exported(n.parent().unwrap())
                && !sym.name.is_empty()
                && self.node(&sym).and_then(|d| d.parent()).is_some_and(|d| !exported(d))
            {
                errors.push(issue(p, E::Inaccessible))
            }

            links.insert(id.text(), (sym, bare, p));
        }

        let mut done: Map<String, Symbol> = Map::new();

        for &name in links.keys() {
            if done.contains_key(name) {
                continue;
            }

            let mut v = Symbol::local(m, name);
            let mut chain = Vec::new();
            let mut seen = Set::new();

            while &*v.module == m {
                if let Some(cached) = done.get(&*v.name) {
                    v = cached.clone();
                    break;
                }

                let Some((next, bare, p)) = links.get(&*v.name) else {
                    break;
                };

                if !seen.insert(v.name.clone()) {
                    errors.push(issue(*p, E::Cycle));
                    break;
                }

                chain.push((v.clone(), *bare));

                v = next.clone()
            }

            for (alias, bare) in chain.into_iter().rev() {
                if !bare {
                    v = alias.clone()
                }

                done.insert(alias.name.to_string(), v.clone());
            }
        }

        let scope = self.modules.get_mut(m).unwrap();

        for (name, target) in done {
            if let Some(id) = scope.exports.get_mut(&name) {
                *id = target.clone()
            }

            scope.visible.insert(name, target);
        }
    }

    fn generic_header(&self, module: &str, list: Node<'_>, errors: &mut Vec<Issue>) {
        let mut keys = Set::new();
        let mut defaults = false;

        for g in list.parts().filter(|n| n.kind() == K::Generic) {
            let Some(id) = g.name() else {
                continue;
            };

            let key = id.text();

            if keys.contains(key)
                || is_builtin_type(key)
                || matches!(key, "ordered_scalar" | "scalar")
                || self.resolve(module, key).is_some()
            {
                errors.push(issue(id, E::Duplicate));
            }

            let bound = g.child(K::Path);
            let constant = g.parts().any(|n| n.token_kind() == Some(Token::Const));
            let numeric = bound.is_some_and(|b| matches!(path(b).as_str(), "ordered_scalar" | "scalar" | "complex"));

            if let Some(b) = bound {
                let valid = if constant {
                    path(b) == "int"
                } else {
                    numeric
                        || (path(b) == "dataset" && g.child(K::TypeArguments).is_some())
                        || matches!(path(b).as_str(), "space" | "qty" | "unit" | "point")
                        || self
                            .resolve(module, &path(b))
                            .and_then(|s| self.node(&s))
                            .is_some_and(|n| n.kind() == K::Dimension)
                };

                if let Some(args) = g.child(K::TypeArguments) {
                    let component = args.child(K::Type);

                    let ok = matches!(path(b).as_str(), "point" | "complex" | "dataset")
                        && args
                            .parts()
                            .filter(|n| {
                                !n.kind().token() || n.kind() == K::Integer || n.token_kind() == Some(Token::Question)
                            })
                            .count()
                            == 1
                        && component.is_some_and(|ty| {
                            let key = path(ty);

                            path(b) == "dataset"
                                || keys.contains(key.as_str())
                                || (path(b) == "complex" && matches!(key.as_str(), "rational" | "real"))
                        });

                    if !ok {
                        errors.push(issue(args, E::TypeMismatch));
                    }
                }

                if !valid {
                    errors.push(issue(b, E::TypeMismatch));
                }
            }

            if let Some(t) = g.child(K::Type) {
                defaults = true;

                if bound.is_some() && !numeric {
                    errors.push(issue(t, E::TypeMismatch));
                }

                for p in t.descendants().filter(|n| n.kind() == K::Path) {
                    let reference = path(p);

                    if !is_builtin_type(&reference)
                        && reference != "row"
                        && !keys.contains(reference.as_str())
                        && self.resolve(module, &reference).is_none()
                    {
                        errors.push(issue(p, E::Unknown));
                    }
                }
            } else if defaults {
                errors.push(issue(g, E::Missing));
            }

            keys.insert(key);
        }
    }

    fn local_links(&mut self, errors: &mut Vec<Issue>, stop: &dyn Cancellation) -> Result<(), Cancelled> {
        let mut selections = Vec::new();

        for (m, t) in &self.trees {
            if let Some(header) = t.roots().next().and_then(|n| n.child(K::Path))
                && let Some(last) = header.parts().filter(|n| n.kind() == K::Identifier).last()
            {
                self.links.insert(last.span(), last.span());
            }

            for d in t.roots().filter(|n| n.kind() == K::Declaration).filter_map(declaration) {
                stop.check()?;

                let mut names = Map::new();

                if let Some(list) = d.child(K::GenericList) {
                    self.generic_header(m, list, errors);

                    for id in list.parts().filter(|n| n.kind() == K::Generic).filter_map(|n| n.name()) {
                        names.insert(id.text(), id.span());
                    }
                }

                let mut outputs = Set::new();

                for n in scope_members(d) {
                    if matches!(n.kind(), K::Generic | K::DataRole) {
                        continue;
                    }

                    let Some(id) = n.name() else {
                        continue;
                    };

                    if matches!(n.kind(), K::Data | K::ResearchSample) {
                        // These declarations have their own validation in the study binder.
                        names.insert(id.text(), id.span());
                        continue;
                    }

                    if n.kind() == K::Output {
                        if !outputs.insert(id.text()) {
                            errors.push(issue(id, E::Duplicate))
                        }

                        if !n.parts().any(|e| e.token_kind() == Some(Token::Assign)) {
                            continue;
                        }
                    }

                    if let Some(first) = names.insert(id.text(), id.span()) {
                        errors.push(issue(id, E::Duplicate).with_related(first))
                    }
                }

                let mut expressions = Vec::new();
                let mut nested = Vec::new();
                let mut has_locals = false;

                for n in d.descendants() {
                    // Names inside methods, lambdas and effect bodies belong
                    // to that scope even when a sibling uses the same spelling.
                    while nested.last().is_some_and(|(end, _)| *end <= n.range().start) {
                        nested.pop();
                    }

                    if matches!(n.kind(), K::Method | K::Lambda | K::Effects) {
                        let mut inner = Map::new();

                        for child in scope_members(n) {
                            if let Some(id) = child.name() {
                                inner.insert(id.text(), id.span());
                            }
                        }

                        nested.push((n.range().end, inner));
                    }

                    has_locals |= matches!(n.kind(), K::Let | K::Loop);

                    if n.kind() == K::Postfix
                        && n.parts().any(|part| {
                            matches!(part.kind(), K::Member | K::Initializer)
                                || part.kind() == K::Arguments
                                    && part.parts().any(|a| a.kind() == K::Argument && a.name().is_some())
                        })
                    {
                        expressions.push(n);
                    }

                    if n.kind() == K::Path {
                        let full = path(n);

                        if type_keyword(n, &full) {
                            continue;
                        }

                        if let Some(target) =
                            self.resolve(m, &full).and_then(|id| self.node(&id)).and_then(|n| n.name())
                        {
                            let target = target.span();

                            self.links.insert(n.span(), target);

                            if full.contains('.')
                                && let Some(last) = n.parts().filter(|p| p.kind() == K::Identifier).last()
                            {
                                self.links.insert(last.span(), target);
                            }
                        }
                    } else if n.kind() == K::Identifier {
                        let Some(parent) = n.parent() else {
                            continue;
                        };

                        if matches!(
                            parent.kind(),
                            K::Parameter | K::Partition | K::Generic | K::Output | K::Method | K::DataRole
                        ) {
                            if parent.name().is_some_and(|id| id.span() == n.span()) {
                                self.links.insert(n.span(), n.span());
                            }

                            continue;
                        }

                        if matches!(parent.kind(), K::Member | K::Argument | K::ColumnMap)
                            || parent.kind() == K::Path
                                && (parent.parts().any(|p| p.token_kind() == Some(Token::Dot))
                                    || type_keyword(parent, n.text()))
                        {
                            continue;
                        }

                        if let Some(&target) = nested
                            .iter()
                            .rev()
                            .find_map(|(_, scope)| scope.get(n.text()))
                            .or_else(|| names.get(n.text()))
                        {
                            self.links.insert(n.span(), target);
                        } else if let Some(target) =
                            self.resolve(m, n.text()).and_then(|id| self.node(&id)).and_then(|n| n.name())
                        {
                            self.links.insert(n.span(), target.span());
                        }
                    }
                }

                if let Some(id) = d.name() {
                    self.links.insert(id.span(), id.span());
                }

                if has_locals {
                    locals(d, usize::MAX, |id, target| {
                        self.links.insert(id.span(), target);
                    });
                }

                // Resolve labels only after shadowing and local receivers
                // have been bound. One pass serves all editor queries.
                for expr in expressions {
                    self.member_links(m, t, d, expr, &mut selections);
                }

                self.links.extend(selections.drain(..));
            }
        }

        Ok(())
    }

    pub fn definition(&self, span: SourceSpan) -> Option<SourceSpan> {
        self.links.get(&span).copied()
    }

    fn linked_owner<'a>(&'a self, tree: &'a SyntaxTree, site: Node<'_>) -> Option<Node<'a>> {
        let span = self.definition(site.span())?;
        let file = span.source().file;

        let origin = if file == tree.source().revision().file {
            tree
        } else {
            self.tree(self.module_for(file)?)?
        };

        origin.token_at(span.range().start)?.parent()
    }

    /// Resolve editor roles against the declaration, including across imports.
    /// In a recovered tree, use the syntax at the occurrence as a fallback.
    pub fn identifier_role(&self, tree: &SyntaxTree, site: Node<'_>) -> Option<K> {
        let parent = site.parent()?;

        if let Some(owner) = self.linked_owner(tree, site) {
            if owner.kind() == K::Generic && owner.parts().next()?.token_kind() != Some(Token::Const) {
                return Some(K::Type);
            }

            return Some(owner.kind());
        }

        if parent.kind() == K::Argument {
            return Some(if parent.parent()?.kind() == K::Initializer {
                K::Field
            } else {
                K::Parameter
            });
        }

        if parent.kind() == K::Path {
            if parent.parts().nth(1).is_none() && type_keyword(parent, site.text()) {
                return Some(K::Keyword);
            }

            if parent.parent().is_some_and(|n| n.kind() == K::Type)
                && parent.significant().next_back()?.span() == site.span()
            {
                return Some(K::Type);
            }
        }

        // An ordinary binding named origin takes precedence over the point origin.
        if site.token_kind() == Some(Token::Origin)
            && parent.kind() == K::Postfix
            && parent.child(K::Arguments).is_none()
        {
            return Some(K::Keyword);
        }

        Some(parent.kind())
    }

    /// Scan existing edges on demand. Only token occurrences belong in a
    /// references result, even if an enclosing path has a binding as well.
    pub fn references<'a>(
        &'a self,
        target: SourceSpan,
        include_declaration: bool,
        stop: &'a dyn Cancellation,
    ) -> impl Iterator<Item = SourceSpan> + 'a {
        self.links
            .iter()
            .take_while(move |_| !stop.cancelled())
            .filter_map(move |(&site, &dest)| {
                if dest != target || (!include_declaration && site == target) {
                    return None;
                }

                let tree = self.tree(self.module_for(site.source().file)?)?;
                let token = tree.token_at(site.range().start)?;

                (token.span() == site && token.kind() == K::Identifier).then_some(site)
            })
    }

    pub fn completions(&self, file: u64, at: usize) -> Set<&str> {
        self.module_for(file)
            .and_then(|module| self.tree(module))
            .map(|tree| self.editor_completions(tree, at))
            .unwrap_or_default()
    }

    pub fn editor_completions<'a>(&'a self, tree: &'a SyntaxTree, at: usize) -> Set<&'a str> {
        self.completion_declarations(tree, at).into_keys().collect()
    }

    /// Keep a borrowed declaration with each label. Inner bindings replace
    /// outer ones, including their documentation. No strings survive the query.
    pub fn completion_declarations<'a>(&'a self, tree: &'a SyntaxTree, at: usize) -> Map<&'a str, Node<'a>> {
        let mut items = Map::new();

        if let Some(module) = self.module_for(tree.source().revision().file) {
            let scope = &self.modules[module];

            for (name, symbol) in &scope.visible {
                if !scope.ambiguous.contains(name)
                    && let Some(node) = self.node(symbol)
                {
                    items.insert(name.as_str(), node);
                }
            }
        } else {
            // Recovered trees still supply names while editing.
            for node in tree.roots().filter(|n| n.kind() == K::Declaration).filter_map(declaration) {
                if let Some(name) = node.name() {
                    items.insert(name.text(), node);
                }
            }
        }

        if let Some(site) = tree.token_at(at) {
            let scopes = std::iter::successors(Some(site), |node| node.parent())
                .filter(|node| {
                    matches!(node.kind(), K::Method | K::Lambda | K::Effects)
                        || node.parent().is_some_and(|parent| parent.kind() == K::Declaration)
                })
                .collect::<Vec<_>>();

            for scope in scopes.into_iter().rev() {
                for member in scope_members(scope) {
                    if let Some(name) = member.name() {
                        items.insert(name.text(), member);
                    }
                }

                if let Some(block) = scope.child(K::Block).filter(|b| b.range().contains(&at)) {
                    let local = locals(block, at, |_, _| {});

                    for name in local.names_at(at) {
                        if let Some(site) = local.lookup(name, at)
                            && let Some(node) = tree.token_at(site.range().start).and_then(|id| id.parent())
                        {
                            items.insert(name, node);
                        }
                    }
                }
            }
        }

        items
    }
}

fn scope_members(scope: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    scope
        .parts()
        .filter(|node| {
            matches!(
                node.kind(),
                K::Input
                    | K::ParameterPort
                    | K::Observation
                    | K::Output
                    | K::Definition
                    | K::Instance
                    | K::Premise
                    | K::Field
                    | K::Method
                    | K::Variant
                    | K::Parameter
                    | K::State
                    | K::Driver
                    | K::Constant
                    | K::Resource
                    | K::Link
                    | K::Owner
                    | K::Population
                    | K::Sample
                    | K::Role
                    | K::EventOutput
                    | K::Trigger
                    | K::Occurrence
                    | K::Process
                    | K::Data
                    | K::ResearchSample
                    | K::DataRole
            )
        })
        .chain(
            scope
                .child(K::Parameters)
                .into_iter()
                .flat_map(|p| p.parts())
                .filter(|p| p.kind() == K::Parameter),
        )
        .chain(
            scope
                .child(K::GenericList)
                .into_iter()
                .flat_map(|p| p.parts())
                .filter(|p| p.kind() == K::Generic),
        )
}

fn prefixes(s: &str) -> impl Iterator<Item = &str> {
    std::iter::once(s).chain(s.rmatch_indices('.').map(|(i, _)| &s[..i]))
}

/// Only an unqualified type spelling can denote a primitive. A field,
/// argument or ordinary expression with the same spelling is still a name.
fn type_keyword(path: Node<'_>, name: &str) -> bool {
    let Some(owner) = path.parent() else {
        return false;
    };

    match owner.kind() {
        K::Type => {
            if owner.parts().next().and_then(|n| n.token_kind()) == Some(Token::View) {
                name == "dataset" && owner.child(K::TypeArguments).is_some()
            } else {
                is_builtin_type(name)
            }
        }
        K::Generic => is_builtin_type(name) || matches!(name, "scalar" | "ordered_scalar" | "dataset"),
        _ => false,
    }
}
