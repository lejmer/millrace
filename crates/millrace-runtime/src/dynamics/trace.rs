//! Store dispatch metadata once per contiguous group of effects. Inspection
//! expands records lazily, preserving trace order and the external JSON schema.
use super::{Outcome, Record};
use serde::{Deserialize, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Span {
    tick: u64,
    batch: u32,
    route: u32,
    sequence: u64,
    delivery: u64,
    end: usize,
}

impl Span {
    fn record(self, outcome: Outcome) -> Record {
        Record {
            at: super::Time::new(self.tick, self.batch),
            route: self.route,
            sequence: self.sequence,
            delivery: self.delivery,
            outcome,
        }
    }
}

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Log {
    #[serde(deserialize_with = "super::decode::bulk")]
    spans: Vec<Span>,
    #[serde(deserialize_with = "super::decode::bulk")]
    outcomes: Vec<Outcome>,
}

impl Log {
    pub fn push(&mut self, r: Record) {
        self.outcomes.push(r.outcome);

        let end = self.outcomes.len();

        if let Some(last) = self.spans.last_mut()
            && last.delivery == r.delivery
            && last.sequence == r.sequence
            && last.route == r.route
            && last.tick == r.at.tick
            && last.batch == r.at.batch
        {
            last.end = end;
        } else {
            self.spans.push(Span {
                tick: r.at.tick,
                batch: r.at.batch,
                route: r.route,
                delivery: r.delivery,
                sequence: r.sequence,
                end,
            });
        }
    }

    pub fn restore(&mut self, routes: usize) -> bool {
        super::checkpoint::trim_log(&mut self.spans);
        super::checkpoint::trim_log(&mut self.outcomes);

        let mut start = 0;

        for span in &self.spans {
            if span.end <= start || span.route as usize >= routes {
                return false;
            }

            start = span.end;
        }

        start == self.outcomes.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace<'a>(pub(super) &'a Log);

impl<'a> Trace<'a> {
    pub fn len(self) -> usize {
        self.0.outcomes.len()
    }

    pub fn is_empty(self) -> bool {
        self.0.outcomes.is_empty()
    }

    pub fn last(self) -> Option<Record> {
        Some(self.0.spans.last()?.record(*self.0.outcomes.last()?))
    }

    pub fn iter(self) -> impl ExactSizeIterator<Item = Record> + 'a {
        self.from_index(0)
    }

    /// Seek directly to a page of evidence, even late in a long run.
    pub fn from_index(self, offset: usize) -> impl ExactSizeIterator<Item = Record> + 'a {
        let offset = offset.min(self.len());

        let mut i = if offset == 0 {
            0
        } else {
            self.0.spans.partition_point(|s| s.end <= offset)
        };

        self.0.outcomes[offset..].iter().enumerate().map(move |(j, &outcome)| {
            if self.0.spans[i].end == offset + j {
                i += 1
            }

            self.0.spans[i].record(outcome)
        })
    }
}

impl Serialize for Trace<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}
