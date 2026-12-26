//! Build once per immutable input revision. No clone of strings on lookup.
use millrace_assumption_ir::register::{Content, Context, Rule};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq, Eq)]
pub enum Conflict {
    Invalid(String),
    Overlap(String, String),
    Revision(String, String),
    Unit(String, String),
    Dependency(String),
}

#[derive(Debug)]
pub struct Register {
    entries: Box<[Rule]>,
    by_target: BTreeMap<String, Vec<usize>>,
    consumers: BTreeMap<String, Vec<usize>>,
}

fn compatible<T: Eq>(a: Option<T>, b: Option<T>) -> bool {
    a.is_none() || b.is_none() || a == b
}

fn applies(r: &Rule, c: Context) -> bool {
    r.available <= c.known
        && r.start <= c.effective
        && c.effective < r.end
        && r.entity.is_none_or(|v| v == c.entity)
        && r.information.is_none_or(|v| v == c.information)
        && r.private_to.is_none_or(|v| v == c.observer)
}

impl Register {
    pub fn build(mut entries: Vec<Rule>) -> Result<Self, Conflict> {
        entries.sort_unstable_by(|a, b| (&a.id, a.revision).cmp(&(&b.id, b.revision)));

        let mut by_target: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut consumers: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let ids: BTreeSet<_> = entries.iter().map(|r| r.id.as_str()).collect();

        for (i, r) in entries.iter().enumerate() {
            if r.start >= r.end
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

                if !found.is_ok_and(|j| entries[j].target == r.target && entries[j].priority < r.priority) {
                    return Err(Conflict::Dependency(id.clone()));
                }
            }

            for key in &r.dependencies {
                if !ids.contains(key.as_str()) {
                    return Err(Conflict::Dependency(key.clone()));
                }

                consumers.entry(key.clone()).or_default().push(i);
            }

            by_target.entry(r.target.clone()).or_default().push(i);
        }

        // Sweep by effective interval. Revisions of the same stable ID
        // supersede earlier vintages only on their declared intervals.
        for group in by_target.values_mut() {
            group.sort_unstable_by_key(|&i| (entries[i].entity, entries[i].start, i));

            let global = &group[..group.partition_point(|&i| entries[i].entity.is_none())];
            let mut last = None;

            let mut active: Vec<usize> = vec![];
            let first = &entries[group[0]];

            for &i in group.iter() {
                let r = &entries[i];

                if r.unit != first.unit {
                    return Err(Conflict::Unit(first.origin.clone(), r.origin.clone()));
                }

                if last != r.entity {
                    active.clear();
                    last = r.entity;
                }

                active.retain(|&j| entries[j].end > r.start);

                let defaults = if r.entity.is_some() {
                    global
                } else {
                    &[]
                };

                for &j in active.iter().chain(defaults.iter().take_while(|&&j| entries[j].start < r.end)) {
                    if entries[j].end <= r.start {
                        continue;
                    }

                    let a = &entries[j];

                    let (high, low) = if a.priority > r.priority {
                        (a, r)
                    } else {
                        (r, a)
                    };

                    let explicit = high.priority > low.priority
                        && high.overrides.iter().any(|(id, rev)| id == &low.id && *rev == low.revision);

                    if !explicit
                        && a.id != r.id
                        && compatible(a.entity, r.entity)
                        && compatible(a.information, r.information)
                        && compatible(a.private_to, r.private_to)
                    {
                        return Err(Conflict::Overlap(a.origin.clone(), r.origin.clone()));
                    }
                }

                active.push(i);
            }
        }

        Ok(Self { entries: entries.into(), by_target, consumers })
    }

    pub fn resolve(&self, target: &str, c: Context) -> Option<&Rule> {
        let group = self.by_target.get(target)?;

        // The global bucket and this entity are the only possible matches.
        let local = group.partition_point(|&i| self.entries[i].entity < Some(c.entity));

        let end = group
            .partition_point(|&i| (self.entries[i].entity, self.entries[i].start) <= (Some(c.entity), c.effective));

        let global = group.partition_point(|&i| (self.entries[i].entity, self.entries[i].start) <= (None, c.effective));

        group[..global]
            .iter()
            .chain(&group[local..end])
            .map(|&i| &self.entries[i])
            .filter(|r| applies(r, c))
            .max_by_key(|r| (r.priority, r.revision))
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

    pub fn consumers<'a>(&'a self, id: &str, c: Context) -> impl Iterator<Item = &'a Rule> {
        self.consumers
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| &self.entries[i])
            .filter(move |r| self.resolve(&r.target, c).is_some_and(|x| std::ptr::eq(x, *r)))
    }
}
