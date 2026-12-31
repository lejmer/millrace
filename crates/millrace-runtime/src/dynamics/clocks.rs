//! Transactional occurrence scheduler. Each cursor owns a fixed prediction slot.
//! Retrying a failed batch never consumes a mark or advances a cursor.
mod cursor;
mod deadlines;

use super::{view::View, *};
pub(super) use cursor::Cursor;
use deadlines::Deadlines;
use millrace_backend::dynamics::Ports;
use millrace_execution_ir::clocks::{Schedule, Template};
use millrace_symbols::clocks::{Clock, Source};

/// Pure transformation of a unit exponential innovation into a positive
/// integrated waiting time. Implementations must pin their replay version.
pub trait RenewalLaw: Send + Sync {
    /// Include the implementation and all fixed threshold parameters.
    fn configuration(&self) -> [u8; 32];

    fn name(&self) -> &str;

    fn version(&self) -> u32;

    fn threshold(&self, innovation: f64, ordinal: u64) -> Result<f64, Fault>;
}

struct Context<'a> {
    plan: &'a DynamicPlan,
    data: &'a Snapshot,
    template: &'a Template,
    route: u32,
    law: Option<&'a dyn RenewalLaw>,
}

impl Context<'_> {
    fn threshold(&self, ordinal: u64) -> Result<f64, Fault> {
        let Source::Hazard { shared, .. } = self.template.clock.source else {
            return Err(Fault::Kernel);
        };

        let key = shared.unwrap_or(self.plan.route_ids[self.route as usize].0);
        let x = millrace_stochastic::Stream::threshold(self.data.realisation, key, ordinal, shared.is_some());

        let value = match self.law {
            Some(law) => law.threshold(x, ordinal)?,
            None => x,
        };

        if !value.is_finite() || value <= 0. {
            return Err(Fault::Numerical);
        }

        Ok(value)
    }

    fn delivery(&self, route: u32, id: u64, occurrence: u64) -> Delivery {
        Delivery {
            id,
            occurrence,
            revision: self.plan.revision,
            at: Time::new(self.data.tick, 0),
            occurred: self.data.tick,
            route,
            precedence: None,
            fields: Default::default(),
        }
    }

    fn rate(
        &self,
        kernels: &mut impl Kernels,
        post: Option<&Batch>,
        results: &mut Vec<Option<Value>>,
    ) -> Result<f64, Fault> {
        let Source::Hazard { kernel, .. } = self.template.clock.source else {
            return Ok(0.);
        };

        let event = self.delivery(self.route, 0, 0);

        let view = View {
            plan: self.plan,
            data: self.data,
            event: &event,
            due: &[],
            visible: &[],
            services: post.and_then(|b| b.market.changes()),
            post: post.map(|b| (&b.ledger, &b.writes)),
        };

        let route = self.plan.route(self.route);
        let call = route.call.as_ref().ok_or(Fault::Kernel)?;

        results.clear();

        kernels.evaluate(
            kernel,
            Ports {
                count: call.inputs.len(),
                read: &|i| view.input(i),
                draw: &|_, _, _| Err(Fault::Kernel),
            },
            results,
        )?;

        match results.as_slice() {
            [Some(Value::Real(rate))] if rate.is_finite() && *rate >= 0. => Ok(*rate),
            _ => Err(Fault::Numerical),
        }
    }
}

pub(super) struct Book<'a> {
    layout: &'a Schedule,
    laws: Vec<Option<&'a dyn RenewalLaw>>,
    deadlines: Deadlines,
    initial: Vec<Cursor>,
    staged: Vec<(usize, Cursor)>,
    dirty: Vec<usize>,
    results: Vec<Option<Value>>,
}

impl<'a> Book<'a> {
    pub(super) fn providers(&self) -> impl Iterator<Item = (usize, [u8; 32])> + '_ {
        self.laws
            .iter()
            .enumerate()
            .filter_map(|(i, law)| Some((i, law.as_ref()?.configuration())))
    }

    pub fn new(
        plan: &'a DynamicPlan,
        laws: &[&'a dyn RenewalLaw],
        restored: Option<&Snapshot>,
    ) -> Result<Option<Box<Self>>, Fault> {
        let Some(layout) = plan.clocks.as_deref() else {
            if restored.is_some_and(|d| !d.clocks.is_empty()) {
                return Err(Fault::Checkpoint);
            }

            return Ok(None);
        };

        let mut book = Self {
            layout,
            laws: Vec::with_capacity(layout.templates.len()),
            deadlines: Deadlines::new(layout.count).ok_or(Fault::Exhausted)?,
            initial: vec![],
            staged: vec![],
            dirty: vec![],
            results: vec![],
        };

        for t in &layout.templates {
            let law = if let Source::Hazard { adapter: Some(a), .. } = &t.clock.source {
                let mut matches = laws.iter().copied().filter(|l| l.name() == a.name && l.version() == a.version);
                let law = matches.next().ok_or(Fault::Provider)?;

                if matches.next().is_some() {
                    return Err(Fault::Duplicate);
                }

                Some(law)
            } else {
                None
            };

            book.laws.push(law);
        }

        if let Some(data) = restored
            && (!data.clocks.is_empty() || data.sequence != 0 || data.tick != plan.start)
        {
            if data.clocks.len() != layout.count {
                return Err(Fault::Checkpoint);
            }

            for (i, c) in data.clocks.iter().enumerate() {
                if !c.validate(&layout.templates[book.index(i)].clock, plan, data) {
                    return Err(Fault::Checkpoint);
                }

                book.deadlines.update(i, c.next);
            }
        }

        Ok(Some(Box::new(book)))
    }

    fn index(&self, i: usize) -> usize {
        self.layout.templates.partition_point(|t| t.first <= i) - 1
    }

    fn context<'b>(&self, plan: &'b DynamicPlan, data: &'b Snapshot, i: usize) -> Context<'b>
    where
        'a: 'b,
    {
        let index = self.index(i);
        let template = &self.layout.templates[index];

        Context {
            plan,
            data,
            template,
            route: template.routes.start + (i - template.first) as u32,
            law: self.laws[index],
        }
    }

    pub fn ensure(&mut self, plan: &DynamicPlan, data: &Snapshot, kernels: &mut impl Kernels) -> Result<(), Fault> {
        if !data.clocks.is_empty() || self.initial.len() == self.layout.count {
            return Ok(());
        }

        self.initial.clear();
        self.deadlines.clear();
        self.initial.reserve(self.layout.count);

        for i in 0..self.layout.count {
            let ctx = self.context(plan, data, i);
            let mut cursor = Cursor::new(plan.start);

            cursor.initialise(&ctx, ctx.rate(kernels, None, &mut self.results)?)?;

            self.deadlines.update(i, cursor.next);

            self.initial.push(cursor);
        }

        Ok(())
    }

    pub fn next(&self) -> Option<Time> {
        self.deadlines.next().map(|tick| Time::new(tick, 0))
    }

    fn row(&self, data: &Snapshot, i: usize) -> Cursor {
        if data.clocks.is_empty() {
            self.initial[i]
        } else {
            data.clocks[i]
        }
    }

    pub fn stage(
        &mut self,
        plan: &DynamicPlan,
        data: &Snapshot,
        at: Time,
        due: &mut Vec<Delivery>,
    ) -> Result<u64, Fault> {
        self.staged.clear();

        let mut next = data.next;

        if at.batch == 0 {
            self.deadlines.due(at.tick, &mut self.dirty);

            for &i in &self.dirty {
                let ctx = self.context(plan, data, i);
                let mut cursor = self.row(data, i);
                let first = cursor.ordinal;

                cursor.fire(&ctx)?;

                let routes = if ctx.template.count == 1 {
                    ctx.template.routes.clone()
                } else {
                    ctx.route..ctx.route + 1
                };

                for route in routes {
                    for ordinal in first..cursor.ordinal {
                        let key = occurrence(8, &[ctx.template.identity, ordinal]);

                        due.push(ctx.delivery(route, next, key));
                        next = next.checked_add(1).ok_or(Fault::Exhausted)?;
                    }
                }

                self.staged.push((i, cursor));
            }
        }

        Ok(next)
    }

    fn invalidate(&mut self, indices: Option<&Vec<usize>>, lane: u32) {
        for &idx in indices.into_iter().flatten() {
            let t = &self.layout.templates[idx];

            self.dirty.push(t.first + lane as usize);
        }
    }

    pub fn refresh(
        &mut self,
        plan: &DynamicPlan,
        data: &Snapshot,
        batch: &Batch,
        kernels: &mut impl Kernels,
    ) -> Result<(), Fault> {
        self.dirty.clear();

        let families = plan.families.as_ref();

        for (slot, _) in batch.writes.iter() {
            let (s, lane) = families.map_or((slot, 0), |f| f.states.locate(slot));

            self.invalidate(self.layout.states.get(&s), lane);
        }

        for slot in batch.ledger.affected_accounts() {
            let (a, lane) = families.map_or((slot, 0), |f| f.accounts.locate(slot));

            self.invalidate(self.layout.accounts.get(&a), lane);
        }

        for slot in batch.ledger.journal.changed_positions() {
            let (position, lane) = families.map_or((slot, 0), |f| f.positions.locate(slot));

            self.invalidate(self.layout.positions.get(&position), lane);
        }

        self.dirty.sort_unstable();
        self.dirty.dedup();

        let fired = self.staged.len();

        for &i in &self.dirty {
            let ctx = self.context(plan, data, i);

            if ctx.template.clock.stop_before.is_some_and(|until| data.tick >= until) {
                continue;
            }

            let rate = ctx.rate(kernels, Some(batch), &mut self.results)?;

            if let Ok(j) = self.staged[..fired].binary_search_by_key(&i, |&(i, _)| i) {
                self.staged[j].1.reprice(&ctx, rate)?;
            } else {
                let mut cursor = self.row(data, i);

                if cursor.rate != rate {
                    cursor.reprice(&ctx, rate)?;
                    self.staged.push((i, cursor));
                }
            }
        }

        Ok(())
    }

    pub fn publish_initial(&mut self, data: &mut Snapshot) {
        if data.clocks.is_empty() {
            data.clocks = std::mem::take(&mut self.initial)
        }
    }

    pub fn commit(&mut self, data: &mut Snapshot) {
        self.publish_initial(data);

        for (i, cursor) in self.staged.drain(..) {
            data.clocks[i] = cursor;

            self.deadlines.update(i, cursor.next);
        }
    }
}
