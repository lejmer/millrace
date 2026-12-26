//! Explicit continuity for renames and moves. Binding establishes the
//! declarations on both sides. A mapping is never an equivalence proof.
use super::Revision;
use crate::{Reply, fail};
use std::collections::{BTreeMap, BTreeSet};

impl Revision {
    pub fn inherit(&mut self, old: &Self, moves: &BTreeMap<String, String>) -> Reply<()> {
        if moves.is_empty() && old.identities.is_empty() {
            return Ok(());
        }

        let before = old.workspace.elements();
        let after = self.workspace.elements();
        let source: BTreeMap<_, _> = before.iter().map(|e| (&e.id, e)).collect();
        let destination: BTreeMap<_, _> = after.iter().map(|e| (&e.id, e)).collect();

        if source.len() != before.len() || destination.len() != after.len() {
            return Err(fail("ambiguous"));
        }

        for (from, to) in moves {
            let a = source.get(from).ok_or_else(|| fail("element"))?;
            let b = destination.get(to).ok_or_else(|| fail("element"))?;

            if a.role != b.role {
                return Err(fail("identity"));
            }
        }

        let mut occupied = BTreeSet::new();

        for element in &before {
            let path = &element.id;

            let target = if let Some(new) = moves.get(path) {
                new.clone()
            } else if let Some(new) = moves.get(&element.parent) {
                format!("{new}/{}/{}", element.role, element.name)
            } else {
                path.clone()
            };

            if !destination.contains_key(&target) {
                continue;
            }

            if !occupied.insert(target.clone()) {
                return Err(fail("identity"));
            }

            let origin = old.identities.get(path).unwrap_or(path);

            if &target != origin {
                self.identities.insert(target, origin.clone());
            }
        }

        let mut unique = BTreeSet::new();

        for e in &after {
            if !unique.insert(self.identities.get(&e.id).unwrap_or(&e.id)) {
                return Err(fail("identity"));
            }
        }

        Ok(())
    }
}
