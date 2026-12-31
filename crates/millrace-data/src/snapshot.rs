use crate::{Access, Column, Time, View};
use millrace_base::{Cancellation, Cancelled};
use millrace_core::ColumnId;
use millrace_symbols::Type;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Stable logical family, shared by aliases and later vintages.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Source(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Key {
    pub entity: u64,
    pub event: u64,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fact {
    pub key: Key,
    pub revision: u64,
    pub available: Time,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    Limit,
    InvalidRegistry(usize),
    NamespaceMismatch,
    Cancelled,
    Disorder(usize),
    Duplicate(usize),
    DuplicateColumn(ColumnId),
    InvalidColumn(ColumnId),
    MissingColumn(ColumnId),
    InvalidWindow,
    Stale(Key),
    Changed,
}

impl From<Cancelled> for Error {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

/// The preparation boundary consumes ordered columns. Revisions for the
/// same event and sequence must be adjacent, in ascending revision order.
/// Immutable snapshots can be shared across runs via Arc.
pub struct Snapshot {
    pub(crate) source: Source,
    pub(crate) namespace: Option<crate::Namespace>,
    pub(crate) facts: Vec<Fact>,
    pub(crate) columns: BTreeMap<ColumnId, Column>,
    fingerprint: [u8; 32],
}

impl Snapshot {
    /// Pin the resolved mapping, time rules, authority policy, partitions
    /// and raw content in provenance. Also hash all typed projected values.
    pub fn prepare(
        source: Source,
        provenance: [u8; 32],
        facts: Vec<Fact>,
        columns: Vec<Column>,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        Self::prepare_in(source, None, provenance, facts, columns, stop)
    }

    /// The caller resolves external codes into permanent keys first.
    pub fn prepare_in(
        source: Source,
        namespace: Option<crate::Namespace>,
        provenance: [u8; 32],
        facts: Vec<Fact>,
        columns: Vec<Column>,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        stop.check()?;

        let mut h = Sha256::new();

        h.update(b"millrace projected observations");
        h.update(source.0.to_le_bytes());
        h.update(provenance);
        h.update([namespace.is_some() as u8]);

        if let Some(namespace) = namespace {
            h.update(namespace.0);
        }

        h.update((facts.len() as u64).to_le_bytes());

        for (i, fact) in facts.iter().enumerate() {
            if i % 4096 == 0 {
                stop.check()?;
            }

            if i > 0 {
                let prev = facts[i - 1];

                match (prev.key, prev.revision).cmp(&(fact.key, fact.revision)) {
                    std::cmp::Ordering::Equal => return Err(Error::Duplicate(i)),
                    std::cmp::Ordering::Greater => return Err(Error::Disorder(i)),
                    _ => {}
                }
            }

            for n in [
                fact.key.entity,
                fact.key.event,
                fact.key.sequence,
                fact.available.tick,
            ] {
                h.update(n.to_le_bytes());
            }

            h.update(fact.available.batch.to_le_bytes());
            h.update(fact.revision.to_le_bytes());
        }

        let mut fields = BTreeMap::new();

        for column in columns {
            let id = column.id;

            column.validate(facts.len())?;

            if fields.insert(id, column).is_some() {
                return Err(Error::DuplicateColumn(id));
            }
        }

        for column in fields.values() {
            column.digest(&mut h, stop)?;
        }

        stop.check()?;

        Ok(Self {
            source,
            namespace,
            facts,
            columns: fields,
            fingerprint: h.finalize().into(),
        })
    }

    /// Host metadata. Never expose the inventory or its digest through a view.
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    pub fn verify(&self, expected: [u8; 32]) -> Result<(), Error> {
        if self.fingerprint == expected {
            Ok(())
        } else {
            Err(Error::Changed)
        }
    }

    pub fn ty(&self, id: ColumnId) -> Result<&Type, Error> {
        self.columns.get(&id).map(|c| &c.ty).ok_or(Error::MissingColumn(id))
    }

    pub fn view<'a>(&'a self, decision: Time, access: &'a dyn Access) -> View<'a> {
        View::new(self, decision, access)
    }
}
