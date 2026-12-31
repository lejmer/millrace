//! Moving-clock execution. The queue, continuous prefix and discrete
//! effects all publish only after validation of their respective transition.
mod archive;

pub use archive::{SettledTrades, Trades};

mod batch;
mod clocks;

pub use clocks::RenewalLaw;

mod committed;

pub use committed::Commit;

mod checkpoint;
mod decode;
mod flow;
mod history;
mod network;

pub use network::{Migration, Revision, StockFlow, Visits};

mod queue;
mod trace;
mod view;
mod writes;

pub use trace::Trace;

use millrace_backend::dynamics::Kernels;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_stochastic::CustomLaw;
use millrace_symbols::dynamics::{Delivery, DeliveryOrigin, Time, Value};
use serde::{Deserialize, Serialize};

use batch::Batch;
use flow::{Flow, Solver};
use queue::Queue;

fn occurrence(domain: u8, keys: &[u64]) -> u64 {
    use sha2::{Digest, Sha256};

    let mut hash = Sha256::new().chain_update(b"millrace.occurrence.v1").chain_update([domain]);

    for key in keys {
        hash.update(key.to_le_bytes());
    }

    u64::from_le_bytes(hash.finalize()[..8].try_into().unwrap())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Delivery,
    Market(usize),
    Cancelled(u64),
    Write(u32, Value),
    Record(Value),
    Published(u32, Value),
    Payment {
        from: u32,
        to: u32,
        amount: i64,
        accepted: bool,
    },
    Crossing(u32),
    Queued(u64),
    Routed {
        link: u64,
        delivery: u64,
    },
    Rate(u32, f64),
    Intensity(u32, f64),
    Jump(u32, f64),
    Observed(u32, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub at: Time,
    pub sequence: u64,
    pub route: u32,
    pub delivery: u64,
    pub outcome: Outcome,
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Evidence {
    /// Number of component steps, or clock advances for an empty system.
    pub accepted_steps: u64,
    /// Sum of group widths across accepted and rejected solver trials.
    pub coordinate_trials: u64,
    pub rejected_steps: u64,
    pub max_local_error: f64,
    pub monitored_on_grid: bool,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    clocks: Vec<clocks::Cursor>,
    network: Option<Box<network::Network>>,
    realisation: millrace_symbols::dynamics::Realisation,
    tick: u64,
    last: Option<Time>,
    sequence: u64,
    same_time: u32,
    next: u64,
    state: Vec<Value>,
    market: millrace_markets::State,
    resources: millrace_accounting::market::Resources,
    cash: Vec<i64>,
    posted: Vec<bool>,
    #[serde(deserialize_with = "decode::history")]
    history: Vec<history::Inbox>,
    #[serde(skip)]
    expirations: history::Expirations,
    flows: Vec<Flow>,
    evidence: Evidence,
    trace: trace::Log,
}

pub struct Run<'a> {
    plan: &'a DynamicPlan,
    clocks: Option<Box<clocks::Book<'a>>>,
    inputs: &'a [Delivery],
    queue: Queue,
    data: Snapshot,
    archive: Option<Box<archive::Archive>>,
    batch: Batch,
    solver: Solver<'a>,
    providers: Option<[u8; 32]>,
    due: Vec<Delivery>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Prefix(u64),
    Batch(Time),
    Complete,
}

impl<'a> Run<'a> {
    pub fn new(plan: &'a DynamicPlan) -> Result<Self, Failure> {
        Self::with_laws(plan, &[])
    }

    pub fn with_laws(plan: &'a DynamicPlan, laws: &[&'a dyn CustomLaw]) -> Result<Self, Failure> {
        Self::replicate(plan, laws, plan.realisation)
    }

    pub fn replicate(
        plan: &'a DynamicPlan,
        laws: &[&'a dyn CustomLaw],
        realisation: millrace_symbols::dynamics::Realisation,
    ) -> Result<Self, Failure> {
        Self::with_adapters(plan, laws, &[], realisation)
    }

    pub fn with_adapters(
        plan: &'a DynamicPlan,
        laws: &[&'a dyn CustomLaw],
        renewals: &[&'a dyn RenewalLaw],
        realisation: millrace_symbols::dynamics::Realisation,
    ) -> Result<Self, Failure> {
        if plan.families.as_ref().is_some_and(|f| f.sampled) && realisation != plan.realisation {
            return Err(Fault::Revision.into());
        }

        let solver = Solver::new(plan, laws, realisation)?;
        let clocks = clocks::Book::new(plan, renewals, None)?;

        let mut run = Self {
            plan,
            providers: checkpoint::providers(&solver, clocks.as_deref()),
            clocks,
            inputs: plan.shared_inputs().unwrap_or_default(),
            queue: if plan.shared_inputs().is_some() {
                Queue::default()
            } else {
                Queue::from_events(plan.events.iter().cloned())?
            },
            archive: None,
            data: Snapshot {
                clocks: vec![],
                network: network::Network::new(plan),
                realisation,
                tick: plan.start,
                last: None,
                sequence: 0,
                same_time: 0,
                next: DeliveryOrigin::GENERATED_START,
                state: (0..plan.state_len() as u32).map(|i| plan.state_info(i).2).collect(),
                resources: millrace_accounting::market::Resources::new(plan),
                market: millrace_markets::State::new(&plan.market),
                cash: plan.accounts.iter().map(|a| a.opening).collect(),
                posted: vec![false; plan.claims.len()],
                history: vec![Default::default(); plan.history_len()],
                expirations: Default::default(),
                flows: solver.initial(plan)?,
                evidence: Evidence::default(),
                trace: Default::default(),
            },
            batch: Batch::default(),
            solver,
            due: Vec::new(),
        };

        run.initial_guards()?;

        Ok(run)
    }

    pub fn provider_identity(&self) -> Result<Option<[u8; 32]>, Fault> {
        if self.providers.is_some() && self.providers != checkpoint::providers(&self.solver, self.clocks.as_deref()) {
            return Err(Fault::Revision);
        }

        Ok(self.providers)
    }

    pub fn realisation(&self) -> millrace_symbols::dynamics::Realisation {
        self.data.realisation
    }

    pub fn tick(&self) -> u64 {
        self.data.tick
    }

    /// Most recent committed batch. A continuous advance may have
    /// taken the clock beyond this point without another delivery.
    pub fn last_batch(&self) -> Option<Time> {
        self.data.last
    }

    pub fn sequence(&self) -> u64 {
        self.data.sequence
    }

    pub fn complete_through(&mut self, horizon: u64) -> bool {
        self.tick() == horizon
            && self
                .clocks
                .as_ref()
                .is_none_or(|b| !self.data.clocks.is_empty() && b.next().is_none_or(|t| t.tick > horizon))
            && self.inputs.first().is_none_or(|e| e.at.tick > horizon)
            && self.queue.next().is_none_or(|t| t.tick > horizon)
    }

    /// Materialised messages only. Clock predictions are not cancellable delivery IDs.
    pub fn pending(&self) -> usize {
        self.inputs.len() + self.queue.pending().len()
    }

    pub fn plan(&self) -> &DynamicPlan {
        self.plan
    }

    pub fn market(&self) -> &millrace_markets::State {
        &self.data.market
    }

    pub fn resources(&self) -> &millrace_accounting::market::Resources {
        &self.data.resources
    }

    pub fn available(&self, i: u32) -> Option<i64> {
        Some(self.data.cash.get(i as usize)? - self.data.resources.locked[i as usize])
    }

    pub fn balances(&self) -> &[i64] {
        &self.data.cash
    }

    pub fn state(&self) -> &[Value] {
        &self.data.state
    }

    /// An unsettled trade or a drawn loan is simultaneously a claim and a liability.
    pub fn exposure(&self, index: u32) -> Option<(u32, u32, i64)> {
        let c = self.plan.claims.get(index as usize)?;
        let active = self.data.posted[index as usize] == c.loan;

        let (debtor, creditor) = if c.loan {
            (c.to, c.from)
        } else {
            (c.from, c.to)
        };

        Some((
            debtor,
            creditor,
            if c.loan {
                self.data.resources.debts[index as usize].balance
            } else if active {
                c.amount
            } else {
                0
            },
        ))
    }

    pub fn posted(&self) -> &[bool] {
        &self.data.posted
    }

    pub fn trace(&self) -> Trace<'_> {
        Trace(&self.data.trace)
    }

    pub fn evidence(&self) -> Evidence {
        self.data.evidence
    }

    pub fn process(&self, id: u32) -> Option<f64> {
        self.data.flows.get(id as usize).map(|p| p.value)
    }

    pub fn retained_deliveries(&self, route: u32) -> Option<usize> {
        self.plan.route_ids.get(route as usize)?;

        Some(self.plan.history_slot(route).map_or(0, |slot| self.data.history[slot].len()))
    }

    pub fn inbox(&self, recipient: u32, route: u32) -> Result<&std::collections::VecDeque<Delivery>, Fault> {
        self.plan.route_ids.get(route as usize).ok_or(Fault::Missing)?;

        let r = self.plan.route(route);

        if r.recipient != recipient || !self.plan.history_needs[r.template as usize].archive {
            return Err(Fault::Access);
        }

        Ok(&self.data.history[self.plan.history_slot(route).ok_or(Fault::Access)?])
    }

    pub fn advance(&mut self, horizon: u64, kernels: &mut impl Kernels) -> Result<(), Failure> {
        for _ in 0..self.plan.work_limit {
            if self.step(horizon, kernels)? == Progress::Complete {
                return Ok(());
            }
        }

        if self.complete_through(horizon) {
            return Ok(());
        }

        Err(self.failure(Fault::Exhausted))
    }

    pub fn step(&mut self, horizon: u64, kernels: &mut impl Kernels) -> Result<Progress, Failure> {
        self.try_step(horizon, kernels, |_| Ok(()))
    }

    /// The acceptance hook can veto a trial, for example on cancellation.
    /// No proposed economic values are exposed to the caller.
    pub fn try_step(
        &mut self,
        horizon: u64,
        kernels: &mut impl Kernels,
        accept: impl FnOnce(Progress) -> Result<(), Fault>,
    ) -> Result<Progress, Failure> {
        self.step_with_cost(horizon, kernels, |progress, _| accept(progress))
    }

    /// The host may reject staged history growth before publication. The
    /// estimate charges typed payloads, not allocator or hash-table slack.
    pub fn step_with_cost(
        &mut self,
        horizon: u64,
        kernels: &mut impl Kernels,
        accept: impl FnOnce(Progress, usize) -> Result<(), Fault>,
    ) -> Result<Progress, Failure> {
        self.step_with_capture(horizon, kernels, accept, None)
    }

    /// Demand-only replay can capture the same transition under its original admission budget.
    pub fn step_with_capture(
        &mut self,
        horizon: u64,
        kernels: &mut impl Kernels,
        accept: impl FnOnce(Progress, usize) -> Result<(), Fault>,
        out: Option<&mut Commit>,
    ) -> Result<Progress, Failure> {
        let mut out = out;

        if let Some(c) = out.as_deref_mut() {
            c.clear();
        }

        self.step_inner(horizon, kernels, accept, out)
    }

    /// The output belongs to the caller. A failed trial leaves it empty.
    pub fn step_into(
        &mut self,
        horizon: u64,
        kernels: &mut impl Kernels,
        out: &mut Commit,
    ) -> Result<Progress, Failure> {
        self.step_with_capture(horizon, kernels, |_, _| Ok(()), Some(out))
    }

    fn step_inner(
        &mut self,
        horizon: u64,
        kernels: &mut impl Kernels,
        accept: impl FnOnce(Progress, usize) -> Result<(), Fault>,
        out: Option<&mut Commit>,
    ) -> Result<Progress, Failure> {
        if horizon < self.data.tick || horizon > i64::MAX as u64 {
            return Err(self.failure(Fault::Late));
        }

        if kernels.revision() != self.plan.kernel_revision {
            return Err(self.failure(Fault::Revision));
        }

        if let Some(book) = &mut self.clocks {
            book.ensure(self.plan, &self.data, kernels).map_err(|e| self.failure(e))?;
        }

        let next = self
            .queue
            .next()
            .into_iter()
            .chain(self.inputs.first().map(|e| e.at))
            .chain(self.clocks.as_ref().and_then(|b| b.next()))
            .min();

        if let Some(at) = next
            && at.tick == self.data.tick
        {
            if self.data.same_time >= self.plan.batch_limit {
                let mut failure = self.failure(Fault::Feedback);

                failure.time = at;

                return Err(failure);
            }

            // Input and calendar IDs precede every generated ID. Only
            // materialise the current batch, retaining the slice on veto.
            let shared = self.inputs.iter().take_while(|e| e.at == at).count();

            self.due.extend_from_slice(&self.inputs[..shared]);
            self.queue.take(at, &mut self.due);

            let progress = Progress::Batch(at);

            let queued = self.due.len();
            let base = self.data.next;

            self.batch.current = None;

            let attempt: Result<(), Fault> = (|| {
                if let Some(book) = &mut self.clocks {
                    self.data.next = book.stage(self.plan, &self.data, at, &mut self.due)?;
                }

                self.batch.prepare(self.plan, &self.data, &self.queue, &self.due, kernels)?;

                if let Some(book) = &mut self.clocks {
                    book.refresh(self.plan, &self.data, &self.batch, kernels)?;
                }

                accept(progress, self.batch.history_cost(self.plan))?;

                if let Some(archive) = &mut self.archive {
                    archive.stage(self.batch.market.settlements(&self.data.market, at))?;
                }

                Ok(())
            })();

            if let Err(fault) = attempt {
                let mut failure = self.failure(fault);

                failure.time = at;
                failure.delivery = self.batch.current;
                failure.route = self.due.iter().find(|e| Some(e.id) == failure.delivery).map(|e| e.route);

                self.data.next = base;
                self.due.truncate(queued);

                for e in self.due.drain(shared..) {
                    self.queue.insert(e)
                }

                self.due.clear();

                return Err(failure);
            }

            if let Some(out) = out {
                self.batch.capture(&self.data, &self.due, out);
            }

            if let Some(book) = &mut self.clocks {
                book.commit(&mut self.data)
            }

            self.inputs = &self.inputs[shared..];
            self.batch.commit(self.plan, &mut self.data, &mut self.queue, &mut self.due);

            return Ok(progress);
        }

        if horizon == self.data.tick {
            if let Some(book) = &mut self.clocks {
                book.publish_initial(&mut self.data);
            }

            return Ok(Progress::Complete);
        }

        let end = next.map_or(horizon, |at| horizon.min(at.tick));

        let progress = self
            .advance_prefix(end, |progress| accept(progress, 0))
            .map_err(|fault| self.failure(fault))?;

        if let Some(out) = out {
            self.capture_crossings(out);
        }

        if let Some(book) = &mut self.clocks {
            book.publish_initial(&mut self.data);
        }

        Ok(progress)
    }

    fn failure(&self, fault: Fault) -> Failure {
        Failure {
            fault,
            sequence: self.data.sequence,
            time: Time::new(self.data.tick, 0),
            route: None,
            delivery: None,
            link: None,
        }
    }
}
