//! Build once per immutable input revision. No clone of strings on lookup.
mod history;

use millrace_assumption_ir::register::{Content, Context, Rule};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq, Eq)]
pub enum Conflict {
    Invalid(String),
    Overlap(String, String),
    Revision(String, String),
    Unit(String, String),
    Dependency(String),
    Circular(String),
}

#[derive(Debug)]
pub struct Register {
    entries: Box<[Rule]>,
    by_target: BTreeMap<String, history::Target>,
    consumers: BTreeMap<String, Vec<usize>>,
    reads: BTreeMap<String, Vec<String>>,
}

impl Register {
    pub fn build(mut entries: Vec<Rule>) -> Result<Self, Conflict> {
        entries.sort_unstable_by(|a, b| (&a.id, a.revision).cmp(&(&b.id, b.revision)));

        let mut by_target: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut overrides = BTreeSet::new();
        let mut consumers: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let ids: BTreeSet<_> = entries.iter().map(|r| r.id.as_str()).collect();

        for (i, r) in entries.iter().enumerate() {
            if r.start >= r.end
                || r.trust.expires.is_some_and(|at| at <= r.available)
                || r.trust.withdrawn.is_some_and(|at| at < r.available)
                || r.trust.revisions.keys().any(|id| !r.dependencies.contains(id))
                || (r.category == "attestation"
                    && (r.evidence.is_empty() || r.evidence.iter().any(|reference| reference.trim().is_empty())))
                || [
                    &r.id,
                    &r.target,
                    &r.unit,
                    &r.statement,
                    &r.origin,
                    &r.category,
                    &r.rationale,
                ]
                .iter()
                .any(|s| s.trim().is_empty())
                || (!r.alternatives.is_empty() && !matches!(r.value,Content::Integer(x) if r.alternatives.contains(&x)))
            {
                return Err(Conflict::Invalid(r.origin.clone()));
            }

            if i > 0 {
                let a = &entries[i - 1];

                if a.id == r.id
                    && (a.revision == r.revision
                        || a.target != r.target
                        || a.available > r.available
                        || a.priority != r.priority
                        || a.entity != r.entity
                        || a.information != r.information
                        || a.private_to != r.private_to)
                {
                    return Err(Conflict::Revision(a.origin.clone(), r.origin.clone()));
                }
            }

            for (id, revision) in &r.overrides {
                let found = entries.binary_search_by(|q| (&q.id, q.revision).cmp(&(id, *revision)));

                let Ok(j) = found else {
                    return Err(Conflict::Dependency(id.clone()));
                };

                overrides.insert((i, j));

                if entries[j].target != r.target || entries[j].priority >= r.priority {
                    return Err(Conflict::Dependency(id.clone()));
                }
            }

            for key in &r.dependencies {
                if !ids.contains(key.as_str()) {
                    return Err(Conflict::Dependency(key.clone()));
                }

                consumers.entry(key.clone()).or_default().push(i);
            }

            by_target.entry(&r.target).or_default().push(i);
        }

        let mut targets = BTreeMap::new();

        for (name, mut group) in by_target {
            history::validate(&entries, &mut group, &overrides)?;
            targets.insert(name.to_owned(), history::Target::build(&entries, group));
        }

        Ok(Self {
            entries: entries.into(),
            by_target: targets,
            consumers,
            reads: BTreeMap::new(),
        })
    }

    pub fn resolve(&self, target: &str, c: Context) -> Option<&Rule> {
        self.by_target.get(target)?.resolve(&self.entries, c)
    }

    pub fn search<'a>(&'a self, c: Context, query: &'a str) -> impl Iterator<Item = &'a Rule> {
        self.by_target.keys().filter_map(move |t| self.resolve(t, c)).filter(move |r| {
            [
                &r.id,
                &r.target,
                &r.category,
                &r.statement,
                &r.origin,
                &r.rationale,
                &r.unit,
            ]
            .iter()
            .any(|s| s.contains(query))
                || r.evidence.iter().any(|s| s.contains(query))
        })
    }

    /// Attach structural reads by target. Select the active producer
    /// and consumer for each query, including after a priority override.
    pub fn with_reads(mut self, reads: BTreeMap<String, Vec<String>>) -> Self {
        self.reads = reads;

        self
    }

    fn effective(&self, id: &str, c: Context) -> Option<&Rule> {
        let index = self.entries.partition_point(|r| r.id.as_str() < id);
        let entry = self.entries.get(index)?;

        if entry.id != id {
            return None;
        }

        self.resolve(&entry.target, c).filter(|r| r.id == id)
    }

    /// Follow explicit evidence dependencies through their effective
    /// revisions. Never substitute a different ID for a pinned dependency.
    pub fn evidence(&self, targets: impl IntoIterator<Item = String>, c: Context) -> Result<Vec<&Rule>, Conflict> {
        let mut selected = BTreeMap::new();
        let mut active = BTreeSet::new();
        let mut pending = Vec::new();

        for name in targets {
            pending.push((self.resolve(&name, c).ok_or(Conflict::Dependency(name))?, false));
        }

        // Only active revisions participate. A diamond is legitimate,
        // a back edge to a premise still being justified is circular.
        while let Some((r, exiting)) = pending.pop() {
            if exiting {
                active.remove(&r.target);
                selected.insert(&r.target, r);
                continue;
            }

            if selected.contains_key(&r.target) {
                continue;
            }

            if !r.usable_at(c.known) {
                return Err(Conflict::Dependency(r.id.clone()));
            }

            if !active.insert(&r.target) {
                return Err(Conflict::Circular(r.id.clone()));
            }

            pending.push((r, true));

            for id in &r.dependencies {
                let dependency = self.effective(id, c).ok_or_else(|| Conflict::Dependency(id.clone()))?;

                // A revised attestation cannot silently rejustify a value
                // computed under an earlier version of the same proposition.
                let pin = r.trust.revisions.get(id);

                if pin.is_some_and(|&revision| revision != dependency.revision)
                    || dependency.category == "attestation" && pin.is_none()
                    || pin.is_some() && !dependency.usable_at(r.available)
                {
                    return Err(Conflict::Dependency(id.clone()));
                }

                pending.push((dependency, false));
            }
        }

        Ok(selected.into_values().collect())
    }

    pub fn consumers<'a>(&'a self, id: &str, c: Context) -> impl Iterator<Item = &'a Rule> {
        let active = self.effective(id, c);

        let named = self
            .consumers
            .get(id)
            .filter(|_| active.is_some())
            .into_iter()
            .flatten()
            .map(|&i| &self.entries[i])
            .filter(move |r| self.resolve(&r.target, c).is_some_and(|x| std::ptr::eq(x, *r)));

        let structural = active
            .and_then(|r| self.reads.get(&r.target).map(|reads| (r, reads)))
            .into_iter()
            .flat_map(move |(source, reads)| {
                reads
                    .iter()
                    .filter_map(move |target| self.resolve(target, c))
                    .filter(move |r| !r.dependencies.contains(&source.id))
            });

        named.chain(structural)
    }
}
