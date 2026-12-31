//! Passive close-of-period evidence. The plan is separate from the economic
//! digest. No sampling clock can enter a solver step or a delivery queue.
mod checkpoint;
mod reduce;

use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::dynamics::DynamicPlan;
pub use millrace_model_ir::series::{Audience, Request, SeriesIr, Source};
use millrace_runtime::dynamics::{Commit, Outcome, Progress, Run};
use millrace_symbols::dynamics::{Kind, Time, Value};
use serde::Serialize;
use std::collections::BTreeMap;

pub struct Plan {
    digest: [u8; 32],
    ir: SeriesIr,
    kinds: Vec<Kind>,
    payments: BTreeMap<usize, Vec<usize>>,
    activity: BTreeMap<usize, Vec<usize>>,
    inboxes: BTreeMap<usize, Vec<usize>>,
}

impl Plan {
    pub fn bind(plan: &DynamicPlan, ir: SeriesIr) -> Result<Self, Fault> {
        let kinds = millrace_type_checker::series::check(plan, &ir)?;

        let mut result = Self {
            digest: plan.digest,
            ir,
            kinds,
            payments: BTreeMap::new(),
            activity: BTreeMap::new(),
            inboxes: BTreeMap::new(),
        };

        for (i, r) in result.ir.requests.iter().enumerate() {
            use Source::*;

            match r.source {
                Traffic(t) | Accepted(t) | Rejected(t) | Quantity(t) | Amount(t) => {
                    result.activity.entry(t).or_default().push(i)
                }
                Paid(a) | Received(a) | Refusals(a) => result.payments.entry(a).or_default().push(i),
                Deliveries(route) | Observation { route, .. } => result.inboxes.entry(route).or_default().push(i),
                _ => {}
            }
        }

        Ok(result)
    }

    pub fn specification(&self) -> &SeriesIr {
        &self.ir
    }

    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    pub fn envelopes(&self) -> bool {
        !self.inboxes.is_empty()
    }

    /// The caller supplies the authenticated audience. Owner can inspect all requests.
    pub fn select(&self, name: &str, reader: Audience) -> Result<usize, Fault> {
        self.ir
            .requests
            .iter()
            .position(|r| r.name == name && (reader == Audience::Owner || r.audience == reader))
            .ok_or(Fault::Access)
    }

    pub fn stream(&self, run: &Run<'_>, resumed: bool) -> Result<Stream<'_>, Fault> {
        if self.digest != run.plan().digest {
            return Err(Fault::Revision);
        }

        let elapsed = run.tick() - run.plan().start;

        if !resumed && (elapsed != 0 || run.last_batch().is_some()) {
            return Err(Fault::Late);
        }

        // A bare economic image has no reducer prefix. Never pretend that period was complete.
        let first = if resumed {
            (elapsed + 1).div_ceil(self.ir.period)
        } else {
            0
        };

        let mut stream = Stream {
            plan: self,
            coverage: Coverage { first, next: first, covered_until: run.tick() },
            accumulators: vec![Accumulator::default(); self.kinds.len()],
            scratch: Vec::new(),
            cached: None,
            summary: false,
            failed: false,
            selection: None,
            until: u64::MAX,
            sequence: run.sequence(),
            activations: BTreeMap::new(),
        };

        stream.baselines(run);

        Ok(stream)
    }
}

#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize, PartialEq)]
pub struct Witness {
    pub delivery: u64,
    pub occurred: u64,
    pub visible: Time,
    pub occurrence: u64,
    pub revision: u64,
    pub precedence: Option<usize>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Sample {
    pub request: usize,
    pub period: u64,
    pub start: u64,
    pub close: u64,
    pub ordinal: u64,
    pub actor: Option<usize>,
    pub member: Option<u64>,
    pub value: Option<Value>,
    pub frequency: Option<u64>,
    pub witness: Option<Witness>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Coverage {
    /// Half-open range of completed period numbers.
    pub first: u64,
    pub next: u64,
    /// Exclusive tick frontier including any incomplete suffix.
    pub covered_until: u64,
}

#[derive(Clone, Copy, Default, Serialize, serde::Deserialize)]
struct Accumulator {
    total: i128,
    baseline: i64,
    reading: Option<(Value, Witness)>,
    ambiguous: bool,
}

pub struct Stream<'a> {
    plan: &'a Plan,
    coverage: Coverage,
    accumulators: Vec<Accumulator>,
    scratch: Vec<i64>,
    cached: Option<usize>,
    summary: bool,
    failed: bool,
    selection: Option<usize>,
    until: u64,
    sequence: u64,
    activations: BTreeMap<usize, u64>,
}

#[derive(Debug)]
pub enum Error<E> {
    Invalid(Fault),
    Sink(E),
}

impl<E> From<Fault> for Error<E> {
    fn from(f: Fault) -> Self {
        Self::Invalid(f)
    }
}

impl Stream<'_> {
    /// Successful calls per kernel over the observed run, including incomplete intervals.
    pub fn activations(&self) -> &BTreeMap<usize, u64> {
        &self.activations
    }

    pub fn coverage(&self) -> Coverage {
        self.coverage
    }

    /// A report needs only the last scalar samples. Skip population materialisation
    /// and collapse unobserved, wholly idle gaps in constant work.
    pub fn summary_only(&mut self) {
        self.summary = true;
    }

    /// Restrict replay to one authorised request and a half-open range of periods.
    /// No need to enumerate billions of leading empty periods to page a late close.
    pub fn window(mut self, request: usize, first: u64, limit: u64) -> Result<Self, Fault> {
        if request >= self.plan.kinds.len() || first < self.coverage.next || limit == 0 {
            return Err(Fault::Missing);
        }

        self.selection = Some(request);
        self.coverage.first = first;
        self.coverage.next = first;
        self.until = first.checked_add(limit).ok_or(Fault::InvalidTime)?;

        Ok(self)
    }

    /// Call after each successful step. A prefix changes continuous coordinates only.
    /// All selected discrete stocks still describe every tick before its destination.
    /// Discard this stream and its unpublished output on error.
    pub fn observe<E>(
        &mut self,
        run: &Run<'_>,
        progress: Progress,
        c: &Commit,
        emit: &mut impl FnMut(Sample) -> Result<(), E>,
    ) -> Result<(), Error<E>> {
        if self.failed {
            return Err(Fault::Late.into());
        }

        self.failed = true;
        self.observe_step(run, progress, c, emit)?;
        self.failed = false;

        Ok(())
    }

    fn observe_step<E>(
        &mut self,
        run: &Run<'_>,
        progress: Progress,
        c: &Commit,
        emit: &mut impl FnMut(Sample) -> Result<(), E>,
    ) -> Result<(), Error<E>> {
        if run.plan().digest != self.plan.digest {
            return Err(Fault::Revision.into());
        }

        match progress {
            Progress::Prefix(t) if t == run.tick() && self.sequence.checked_add(1) == Some(run.sequence()) => {
                self.sequence = run.sequence();

                self.close(run, t, emit)
            }
            Progress::Complete if self.sequence == run.sequence() => self.close(run, run.tick() + 1, emit),
            Progress::Batch(at)
                if run.last_batch() == Some(at) && self.sequence.checked_add(1) == Some(run.sequence()) =>
            {
                self.sequence = run.sequence();

                for r in c.records() {
                    if r.sequence != self.sequence || r.at != at {
                        return Err(Fault::Late.into());
                    }

                    if matches!(r.outcome, Outcome::Market(_) | Outcome::Payment { accepted: true, .. }) {
                        self.cached = None;
                    }

                    if r.outcome == Outcome::Delivery
                        && let Some(call) = &run.plan().route(r.route).call
                    {
                        let count = self.activations.entry(call.kernel).or_default();

                        *count = count.checked_add(1).ok_or(Fault::Exhausted)?;
                    }
                }

                if self.coverage.next >= self.until {
                    return Ok(());
                }

                let current = (at.tick - run.plan().start) / self.plan.ir.period;

                if current < self.coverage.next {
                    self.baselines(run);

                    return Ok(());
                }

                if current != self.coverage.next {
                    return Err(Fault::Late.into());
                }

                self.accumulate(run, c)?;

                Ok(())
            }
            _ => Err(Fault::Late.into()),
        }
    }

    /// A committed topology edit advances the economic sequence without
    /// changing any stock, delivering an event or opening another period.
    pub fn observe_edit(&mut self, run: &Run<'_>) -> Result<(), Fault> {
        if self.failed
            || run.plan().digest != self.plan.digest
            || self.sequence.checked_add(1) != Some(run.sequence())
            || run.changes().last().is_none_or(|r| r.sequence != run.sequence())
        {
            return Err(Fault::Revision);
        }

        self.sequence = run.sequence();

        Ok(())
    }

    /// A caller ending on its last permitted transition can prove quiescence
    /// without taking an additional numerical step.
    pub fn finish<E>(
        &mut self,
        run: &mut Run<'_>,
        emit: &mut impl FnMut(Sample) -> Result<(), E>,
    ) -> Result<(), Error<E>> {
        if self.failed || run.plan().digest != self.plan.digest || self.sequence != run.sequence() {
            return Err(Fault::Revision.into());
        }

        if run.complete_through(run.tick()) {
            self.failed = true;
            self.close(run, run.tick() + 1, emit)?;
            self.failed = false;
        }

        Ok(())
    }

    fn accumulate(&mut self, run: &Run<'_>, c: &Commit) -> Result<(), Fault> {
        if !self.plan.activity.is_empty() {
            for r in c.records() {
                let template = run.plan().route(r.route).template;

                let Some(indices) = self.plan.activity.get(&template) else {
                    continue;
                };

                let receipt = match r.outcome {
                    Outcome::Delivery => None,
                    Outcome::Market(i) => {
                        let event = c.event(i).ok_or(Fault::Missing)?;

                        let millrace_markets::Decision::Institution(receipt) = &event.decision else {
                            continue;
                        };

                        Some(receipt)
                    }
                    _ => continue,
                };

                for &i in indices {
                    if self.selection.is_some_and(|id| id != i) {
                        continue;
                    }

                    let delta = match (self.plan.ir.requests[i].source, receipt) {
                        (Source::Traffic(_), None) => 1,
                        (Source::Accepted(_), Some(x)) => i64::from(x.accepted),
                        (Source::Rejected(_), Some(x)) => i64::from(!x.accepted),
                        (Source::Quantity(_), Some(x)) if x.accepted => x.quantity,
                        (Source::Amount(_), Some(x)) if x.accepted => x.amount,
                        _ => 0,
                    };

                    self.accumulators[i].total += i128::from(delta);
                }
            }
        }

        if self.plan.envelopes() && !c.captures_deliveries() {
            return Err(Fault::Missing);
        }

        if !self.plan.payments.is_empty() {
            for record in c.records() {
                let Outcome::Payment { from, to, amount, accepted } = record.outcome else {
                    continue;
                };

                for (id, incoming) in [(from, false), (to, true)] {
                    let Some(indices) = self.plan.payments.get(&id) else {
                        continue;
                    };

                    for &i in indices {
                        if self.selection.is_some_and(|wanted| wanted != i) {
                            continue;
                        }

                        self.accumulators[i].total += match (self.plan.ir.requests[i].source, incoming, accepted) {
                            (Source::Paid(_), false, true) | (Source::Received(_), true, true) => i128::from(amount),
                            (Source::Refusals(_), false, false) => 1,
                            _ => 0,
                        };
                    }
                }
            }
        }

        if self.plan.envelopes() {
            for d in c.deliveries() {
                let Some(indices) = self.plan.inboxes.get(&d.route) else {
                    continue;
                };

                for &i in indices {
                    if self.selection.is_some_and(|wanted| wanted != i) {
                        continue;
                    }

                    let acc = &mut self.accumulators[i];

                    match self.plan.ir.requests[i].source {
                        Source::Deliveries(_) => acc.total += 1,
                        Source::Observation { field, .. } => {
                            let value = d.fields.get(field).ok_or(Fault::Missing)?;

                            let witness = Witness {
                                delivery: d.id,
                                occurred: d.occurred,
                                visible: d.at,
                                occurrence: d.occurrence,
                                revision: d.revision,
                                precedence: d.precedence,
                            };

                            acc.ambiguous = acc
                                .reading
                                .is_some_and(|(_, prev)| prev.visible == d.at && prev.precedence == d.precedence);

                            acc.reading = Some((value, witness));
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }

        Ok(())
    }
}
