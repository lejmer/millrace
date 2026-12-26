//! Decode trusted, checksummed histories directly into final storage.
//! Do not turn a single length hint into an unbounded allocation.
use super::{Queue, history::Inbox};
use millrace_symbols::dynamics::Delivery;
use serde::{
    Deserialize, Deserializer,
    de::{Error, SeqAccess, Visitor},
};
use std::{fmt, marker::PhantomData};

fn capacity<'de, T, A: SeqAccess<'de>>(seq: &A) -> usize {
    seq.size_hint().unwrap_or(0).min((8 << 20) / size_of::<T>().max(1))
}

struct Sequence<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for Sequence<T> {
    type Value = Vec<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("sequence")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
        let mut items = Vec::with_capacity(capacity::<T, _>(&seq));

        while let Some(item) = seq.next_element()? {
            items.push(item)
        }

        Ok(items)
    }
}

pub(super) fn bulk<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    d.deserialize_seq(Sequence(PhantomData))
}

#[derive(Deserialize)]
struct StoredInbox(#[serde(deserialize_with = "bulk")] Vec<Delivery>);

pub(super) fn history<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Inbox>, D::Error> {
    let rows: Vec<StoredInbox> = bulk(d)?;

    Ok(rows.into_iter().map(|row| row.0.into()).collect())
}

pub(super) struct Pending(pub Queue);

impl<'de> Deserialize<'de> for Pending {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_seq(QueueVisitor)
    }
}

struct QueueVisitor;

impl<'de> Visitor<'de> for QueueVisitor {
    type Value = Pending;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("pending deliveries")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Pending, A::Error> {
        let mut q = Queue::with_capacity(capacity::<Delivery, _>(&seq));

        while let Some(e) = seq.next_element::<Delivery>()? {
            if q.get(e.id).is_some() {
                return Err(A::Error::custom("duplicate delivery"));
            }

            q.insert(e);
        }

        Ok(Pending(q))
    }
}
