//! Mutable topology is local to one run. Only the revision journal is
//! durable. Restore validates its transitions and reconstructs adjacency.
mod account;

pub use account::StockFlow;

mod dispatch;
mod replacement;

pub(super) use dispatch::Dispatch;

use super::Run;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::{
    dynamics::DynamicPlan,
    network::{Boundary, NetworkPlan},
};
use millrace_storage::network::Index;
pub use millrace_storage::network::Visits;
use millrace_symbols::network::Change;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub tick: u64,
    pub sequence: u64,
    pub change: Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Migration {
    pub tick: u64,
    pub sequence: u64,
    pub from: [u8; 32],
    pub to: [u8; 32],
}

#[derive(Serialize, Deserialize)]
pub(super) struct Network {
    #[serde(skip)]
    index: Index,
    #[serde(skip)]
    replacement: Vec<Change>,
    changes: Vec<Revision>,
    migrations: Vec<Migration>,
}

impl Network {
    pub(super) fn new(p: &DynamicPlan) -> Option<Box<Self>> {
        p.network.as_ref().map(|plan| {
            Box::new(Self {
                index: Index::new(plan, p.routes.len()),
                replacement: Vec::new(),
                changes: Vec::new(),
                migrations: Vec::new(),
            })
        })
    }

    pub(super) fn rebuild(p: &DynamicPlan, state: Option<&mut Self>, tick: u64, sequence: u64) -> Result<(), Fault> {
        let (network, plan) = match (state, p.network.as_deref()) {
            (None, None) => return Ok(()),
            (Some(network), Some(plan)) => (network, plan),
            _ => return Err(Fault::Checkpoint),
        };

        network.index = Index::new(plan, p.routes.len());

        let mut last = (0, p.start);
        let mut edits = Vec::new();
        let mut migrations = network.migrations.iter().peekable();
        let mut digest = None;
        let mut groups = network.changes.chunk_by(|a, b| a.sequence == b.sequence).peekable();

        while groups.peek().is_some() || migrations.peek().is_some() {
            let at = if migrations
                .peek()
                .is_some_and(|m| groups.peek().is_none_or(|g| m.sequence < g[0].sequence))
            {
                let m = migrations.next().unwrap();

                if digest.is_some_and(|d| d != m.from) || m.from == m.to {
                    return Err(Fault::Checkpoint);
                }

                digest = Some(m.to);

                (m.sequence, m.tick)
            } else {
                let group = groups.next().unwrap();

                edits.clear();

                for r in group {
                    if r.tick != group[0].tick {
                        return Err(Fault::Checkpoint);
                    }

                    edits.push(r.change);
                }

                network
                    .index
                    .apply(plan, group[0].sequence, &edits)
                    .map_err(|_| Fault::Checkpoint)?;

                (group[0].sequence, group[0].tick)
            };

            if at.0 <= last.0 || at.0 > sequence || at.1 < last.1 || at.1 > tick {
                return Err(Fault::Checkpoint);
            }

            last = at;
        }

        if digest.is_some_and(|d| d != p.digest) {
            return Err(Fault::Checkpoint);
        }

        Ok(())
    }
}

impl<'a> Run<'a> {
    fn topology(&self) -> Result<(&NetworkPlan, &Network), Fault> {
        Ok((
            self.plan.network.as_deref().ok_or(Fault::Missing)?,
            self.data.network.as_deref().ok_or(Fault::Missing)?,
        ))
    }

    /// Optimistic concurrency at a committed sequence. Queued work has
    /// already bound its recipient. Only future publications see the edit.
    pub fn edit(&mut self, expected: u64, changes: &[Change]) -> Result<Visits, Fault> {
        if self.data.sequence != expected {
            return Err(Fault::Revision);
        }

        let sequence = expected.checked_add(1).ok_or(Fault::Exhausted)?;
        let p = self.plan.network.as_deref().ok_or(Fault::Missing)?;
        let network = self.data.network.as_mut().ok_or(Fault::Missing)?;
        let visits = network.index.apply(p, sequence, changes)?;

        network.changes.extend(
            changes
                .iter()
                .map(|&change| Revision { tick: self.data.tick, sequence, change }),
        );

        self.data.sequence = sequence;

        Ok(visits)
    }

    pub fn changes(&self) -> &[Revision] {
        self.data.network.as_ref().map_or(&[], |n| &n.changes)
    }

    pub fn migrations(&self) -> &[Migration] {
        self.data.network.as_ref().map_or(&[], |n| &n.migrations)
    }

    pub fn role_status(&self, key: u64) -> Result<(bool, u64), Fault> {
        let (p, n) = self.topology()?;

        let i = p.role(key).ok_or(Fault::Missing)?;

        Ok((n.index.active(i), n.index.revision(i)))
    }

    pub fn link_active(&self, key: u64, at: u64) -> Result<bool, Fault> {
        let (p, n) = self.topology()?;

        if at > self.data.sequence {
            return Err(Fault::Revision);
        }

        let i = p.link(key).ok_or(Fault::Missing)?;

        if at == self.data.sequence {
            return Ok(n.index.connected(i));
        }

        let mut active = p.links[i].active;

        for r in n.changes.iter().take_while(|r| r.sequence <= at) {
            match r.change {
                Change::Connect(k) if k == key => active = true,
                Change::Disconnect(k) if k == key => active = false,
                _ => {}
            }
        }

        Ok(active)
    }

    /// Collapse for inspection only. Expand by resolving the same link keys
    /// in the immutable plan. No synthetic edges are introduced.
    pub fn boundary(&self, subsystem: u32) -> Result<impl Iterator<Item = Boundary> + '_, Fault> {
        let (p, n) = self.topology()?;

        p.subsystems.get(subsystem as usize).ok_or(Fault::Missing)?;

        Ok(p.links.iter().enumerate().filter_map(move |(i, e)| {
            if !n.index.connected(i) {
                return None;
            }

            let outgoing = p.contains(subsystem, e.from as usize);

            (outgoing != p.contains(subsystem, e.to as usize)).then(|| Boundary {
                link: e.key,
                from: p.roles[e.from as usize].key,
                to: p.roles[e.to as usize].key,
                outgoing,
            })
        }))
    }

    /// Identity migration of every stateful slot. The compiler pins all
    /// state, authority, history, solver and timing contracts. Only pure
    /// response bodies can change. No queued message is regenerated.
    pub fn substitute(&mut self, expected: u64, next: &'a DynamicPlan) -> Result<Migration, Fault> {
        if self.data.sequence != expected || self.plan.digest == next.digest {
            return Err(Fault::Revision);
        }

        let current = self.plan.network.as_ref().ok_or(Fault::Missing)?;

        if next.network.as_ref().is_none_or(|p| p.interface != current.interface) {
            return Err(Fault::Incompatible);
        }

        let m = Migration {
            tick: self.data.tick,
            sequence: expected.checked_add(1).ok_or(Fault::Exhausted)?,
            from: self.plan.digest,
            to: next.digest,
        };

        self.data.network.as_mut().unwrap().migrations.push(m);
        self.plan = next;
        self.data.sequence = m.sequence;

        Ok(m)
    }

    pub fn restore_migrated(old: &'a DynamicPlan, next: &'a DynamicPlan, bytes: &[u8]) -> Result<Self, Failure> {
        let mut run = Self::restore(old, bytes)?;

        run.substitute(run.sequence(), next)?;

        Ok(run)
    }
}
