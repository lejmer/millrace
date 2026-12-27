//! One reusable committed transition, independent of trace retention.
use super::{Delivery, DynamicPlan, Failure, Record, Run};
use millrace_markets::Event;

#[derive(Default)]
pub struct Commit {
    pub(super) records: Vec<Record>,
    pub(super) envelopes: bool,
    pub(super) deliveries: Vec<Delivery>,
    pub(super) event_base: usize,
    pub(super) events: Vec<Event>,
    pub(super) solution_base: usize,
    pub(super) solutions: Vec<i64>,
}

impl Commit {
    pub fn new(envelopes: bool) -> Self {
        Self { envelopes, ..Self::default() }
    }

    pub(super) fn clear(&mut self) {
        self.records.clear();
        self.deliveries.clear();
        self.events.clear();
        self.solutions.clear();
    }

    pub fn include_deliveries(&mut self) {
        self.envelopes = true;
    }

    pub fn captures_deliveries(&self) -> bool {
        self.envelopes
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn deliveries(&self) -> &[Delivery] {
        &self.deliveries
    }

    pub fn event(&self, id: usize) -> Option<&Event> {
        self.events.get(id.checked_sub(self.event_base)?)
    }

    pub fn solution(&self, range: std::ops::Range<usize>) -> Option<&[i64]> {
        self.solutions
            .get(range.start.checked_sub(self.solution_base)?..range.end.checked_sub(self.solution_base)?)
    }
}

impl<'a> Run<'a> {
    /// Include initial guard crossings exactly once. Restore starts after its saved cut.
    pub fn new_with_commit(plan: &'a DynamicPlan, out: &mut Commit) -> Result<Self, Failure> {
        out.clear();

        let run = Self::new(plan)?;

        run.capture_crossings(out);

        Ok(run)
    }
}
