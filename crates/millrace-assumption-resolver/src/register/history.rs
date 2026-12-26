//! Sweep half-open intervals. Each active rule belongs to one scope
//! pattern and is indexed by projections of its three concrete selectors.
use super::{Conflict, Context, Rule};
use std::collections::{BTreeMap, BTreeSet};

type Scope = [Option<u64>; 3];

fn scope(r: &Rule) -> Scope {
    [r.entity, r.information, r.private_to]
}

fn mask(s: Scope) -> u8 {
    u8::from(s[0].is_some()) | u8::from(s[1].is_some()) << 1 | u8::from(s[2].is_some()) << 2
}

fn project(s: Scope, bits: u8) -> Scope {
    std::array::from_fn(|i| {
        if bits & (1 << i) != 0 {
            s[i]
        } else {
            None
        }
    })
}

type Active<'a> = BTreeMap<(u8, Scope), BTreeSet<(&'a str, usize)>>;

fn update<'a>(active: &mut Active<'a>, entries: &'a [Rule], index: usize, add: bool) {
    let r = &entries[index];
    let selectors = scope(r);
    let pattern = mask(selectors);
    let item = (r.id.as_str(), index);

    for bits in 0..=pattern {
        if bits & pattern != bits {
            continue;
        }

        let key = (pattern, project(selectors, bits));

        if add {
            active.entry(key).or_default().insert(item);
        } else {
            let set = active.get_mut(&key).unwrap();

            set.remove(&item);

            if set.is_empty() {
                active.remove(&key);
            }
        }
    }
}

pub(super) fn validate(
    entries: &[Rule],
    group: &mut [usize],
    overrides: &BTreeSet<(usize, usize)>,
) -> Result<(), Conflict> {
    let first = &entries[group[0]];

    if let Some(other) = group.iter().map(|&i| &entries[i]).find(|r| r.unit != first.unit) {
        return Err(Conflict::Unit(first.origin.clone(), other.origin.clone()));
    }

    // One stable history may overlap itself at every revision.
    if group.iter().all(|&i| entries[i].id == first.id) {
        return Ok(());
    }

    group.sort_unstable_by_key(|&i| (entries[i].start, i));

    let mut active = Active::new();
    let mut expiry = BTreeSet::new();

    for &i in group.iter() {
        let r = &entries[i];

        while let Some(&(end, j)) = expiry.first() {
            if end > r.start {
                break;
            }

            expiry.pop_first();
            update(&mut active, entries, j, false);
        }

        // For each earlier pattern, only dimensions fixed by both
        // rules must agree. Skip the entire run of same-ID revisions.
        for pattern in 0..8 {
            let key = (pattern, project(scope(r), pattern));

            let Some(bucket) = active.get(&key) else {
                continue;
            };

            let id = r.id.as_str();
            let lower = bucket.range(..(id, 0));
            let upper = bucket.range((id, usize::MAX)..);

            for &(_, j) in lower.chain(upper) {
                if !overrides.contains(&(i, j)) && !overrides.contains(&(j, i)) {
                    return Err(Conflict::Overlap(entries[j].origin.clone(), r.origin.clone()));
                }
            }
        }

        update(&mut active, entries, i, true);
        expiry.insert((r.end, i));
    }

    Ok(())
}

#[derive(Debug)]
struct History {
    rows: Vec<usize>,
    uniform: bool,
}

impl History {
    pub(super) fn build(entries: &[Rule], mut rows: Vec<usize>) -> Self {
        let first = &entries[rows[0]];

        let uniform = rows.iter().all(|&i| {
            let r = &entries[i];

            r.id == first.id && r.start == first.start && r.end == first.end
        });

        if uniform {
            rows.sort_unstable();
        } else {
            rows.sort_unstable_by_key(|&i| (entries[i].start, i));
        }

        Self { rows, uniform }
    }

    pub(super) fn lookup<'a>(&self, entries: &'a [Rule], c: Context) -> Option<&'a Rule> {
        if self.uniform {
            let end = self.rows.partition_point(|&i| entries[i].available <= c.known);

            return self.rows[..end]
                .last()
                .map(|&i| &entries[i])
                .filter(|r| r.start <= c.effective && c.effective < r.end);
        }

        let end = self.rows.partition_point(|&i| entries[i].start <= c.effective);

        self.rows[..end]
            .iter()
            .map(|&i| &entries[i])
            .filter(|r| r.available <= c.known && c.effective < r.end)
            .max_by_key(|r| (r.priority, r.revision))
    }
}

#[derive(Debug)]
pub(super) struct Target(Box<[(Scope, History)]>);

impl Target {
    pub(super) fn build(entries: &[Rule], mut rows: Vec<usize>) -> Self {
        let first = scope(&entries[rows[0]]);

        if rows.iter().all(|&i| scope(&entries[i]) == first) {
            return Self(Box::new([(first, History::build(entries, rows))]));
        }

        rows.sort_unstable_by_key(|&i| scope(&entries[i]));

        let buckets = rows
            .chunk_by(|&a, &b| scope(&entries[a]) == scope(&entries[b]))
            .map(|bucket| (scope(&entries[bucket[0]]), History::build(entries, bucket.to_vec())))
            .collect();

        Self(buckets)
    }

    pub(super) fn resolve<'a>(&self, entries: &'a [Rule], c: Context) -> Option<&'a Rule> {
        let s = [Some(c.entity), Some(c.information), Some(c.observer)];

        if let [(only, history)] = &*self.0 {
            return if project(s, mask(*only)) == *only {
                history.lookup(entries, c)
            } else {
                None
            };
        }

        (0..8)
            .filter_map(|bits| {
                let key = project(s, bits);
                let index = self.0.binary_search_by_key(&key, |pair| pair.0).ok()?;

                self.0[index].1.lookup(entries, c)
            })
            .max_by_key(|r| (r.priority, r.revision))
    }
}
