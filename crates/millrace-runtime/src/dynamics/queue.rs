use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::dynamics::{Delivery, Time};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// Index by identity for cancellation. Lazy tombstones are bounded by periodic compaction.
#[derive(Default)]
pub(super) struct Queue {
    order: BinaryHeap<Reverse<(Time, u64)>>,
    events: HashMap<u64, Delivery>,
}

impl Queue {
    pub(super) fn with_capacity(size: usize) -> Self {
        Self {
            order: BinaryHeap::with_capacity(size),
            events: HashMap::with_capacity(size),
        }
    }

    pub fn from_events(events: impl IntoIterator<Item = Delivery>) -> Result<Self, Fault> {
        let events = events.into_iter();
        let size = events.size_hint().0;

        let mut this = Self::with_capacity(size);

        for e in events {
            this.order.push(Reverse((e.at, e.id)));

            if this.events.insert(e.id, e).is_some() {
                return Err(Fault::Duplicate);
            }
        }

        Ok(this)
    }

    pub fn pending(&self) -> impl ExactSizeIterator<Item = &Delivery> {
        self.events.values()
    }

    pub fn get(&self, id: u64) -> Option<&Delivery> {
        self.events.get(&id)
    }

    pub fn insert(&mut self, e: Delivery) {
        self.order.push(Reverse((e.at, e.id)));

        let old = self.events.insert(e.id, e);

        debug_assert!(old.is_none());
    }

    pub fn cancel(&mut self, id: u64) {
        self.events.remove(&id);

        if self.order.len() > self.events.len().saturating_mul(2) + 64 {
            self.order.retain(|Reverse((_, id))| self.events.contains_key(id));
        }
    }

    pub fn next(&mut self) -> Option<Time> {
        loop {
            let &Reverse((at, id)) = self.order.peek()?;

            if self.events.contains_key(&id) {
                return Some(at);
            }

            self.order.pop();
        }
    }

    pub fn take(&mut self, at: Time, due: &mut Vec<Delivery>) {
        while self.next() == Some(at) {
            let Reverse((_, id)) = self.order.pop().unwrap();

            due.push(self.events.remove(&id).unwrap());
        }
    }
}
