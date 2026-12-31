//! Encode pages from borrowed runtime slices. No per-record JSON tree on the pipe.
use super::Live;
use crate::{Reply, fail};
use millrace::dynamics::{Outcome, Record};
use millrace_protocol::host::{PAGE, VERSION};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, json};

pub type Buffer = Option<Vec<u8>>;
pub type Encoded = Reply<(Value, Buffer)>;

#[derive(Serialize)]
struct ReplyFrame<T> {
    v: u32,
    ok: T,
}

fn emit(value: impl Serialize, wire: Buffer) -> Encoded {
    if let Some(mut out) = wire {
        serde_json::to_writer(&mut out, &ReplyFrame { v: VERSION, ok: value }).map_err(|_| fail("encode"))?;

        Ok((Value::Null, Some(out)))
    } else {
        Ok((serde_json::to_value(value).map_err(|_| fail("encode"))?, None))
    }
}

struct Row<'a> {
    record: Record,
    event: Option<&'a millrace::market::Event>,
}

impl Serialize for Row<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(5 + usize::from(self.event.is_some())))?;
        let r = &self.record;

        map.serialize_entry("at", &r.at)?;
        map.serialize_entry("delivery", &r.delivery)?;

        if let Some(event) = self.event {
            map.serialize_entry("market", event)?;
        }

        map.serialize_entry("outcome", &r.outcome)?;
        map.serialize_entry("route", &r.route)?;
        map.serialize_entry("sequence", &r.sequence)?;

        map.end()
    }
}

struct Records<'a, 'p> {
    live: &'a Live<'p>,
    start: usize,
    count: usize,
}

impl Serialize for Records<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let run = &self.live.run;

        s.collect_seq(run.trace().from_index(self.start).take(self.count).map(|record| {
            let event = match record.outcome {
                Outcome::Market(i) => Some(&run.market().events[i]),
                _ => None,
            };

            Row { record, event }
        }))
    }
}

#[derive(Serialize)]
struct Page<'a, 'p> {
    #[serde(flatten)]
    meta: Value,
    records: Records<'a, 'p>,
}

#[derive(Serialize)]
struct Columns<'a> {
    version: u64,
    offset: usize,
    balance_count: usize,
    state_count: usize,
    units: Vec<usize>,
    owners: Vec<usize>,
    balances: &'a [i64],
    state: &'a [millrace::dynamics::Value],
}

impl Live<'_> {
    pub fn encode_page(&self, start: usize, meta: Option<Value>, wire: Buffer) -> Encoded {
        if start > self.run.trace().len() {
            return Err(fail("range"));
        }

        // A successor advances its cursor to the current snapshot. Include
        // every intervening record, even when it spans several trace pages.
        let count = if meta.is_some() {
            self.run.trace().len() - start
        } else {
            PAGE
        };

        let meta = meta.unwrap_or_else(|| json!({"offset":start}));

        emit(
            Page {
                meta,
                records: Records { live: self, start, count },
            },
            wire,
        )
    }

    pub fn columns(&self, version: u64, offset: usize, wire: Buffer) -> Encoded {
        self.check(version)?;

        let balances = self.run.balances();
        let cells = self.run.state();

        if offset > balances.len().max(cells.len()) {
            return Err(fail("range"));
        }

        let end = offset.saturating_add(PAGE);
        let accounts = &self.run.plan().accounts[offset.min(balances.len())..end.min(balances.len())];

        emit(
            Columns {
                version,
                offset,
                balance_count: balances.len(),
                state_count: cells.len(),
                units: accounts.iter().map(|a| a.unit).collect(),
                owners: accounts.iter().map(|a| a.owner).collect(),
                balances: &balances[offset.min(balances.len())..end.min(balances.len())],
                state: &cells[offset.min(cells.len())..end.min(cells.len())],
            },
            wire,
        )
    }
}
