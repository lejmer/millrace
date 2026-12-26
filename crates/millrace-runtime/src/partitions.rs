//! Conservative barrier execution for independent studies and systems.
//! Plans stay resident at both ends. Only causal cuts and typed edits cross
//! the transport. Messages are for trusted workers on the same replay target.
mod wire;

use crate::dynamics::{Progress, Run};
use millrace_backend::dynamics::Kernels;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_symbols::{dynamics::Realisation, network::Change};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use wire::{Request, Response};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub partitions: usize,
    pub dependencies: usize,
    /// Maximum combined committed image and separately the speculative image.
    pub cut_bytes: usize,
    pub message_bytes: usize,
    pub attempts: u32,
    pub steps: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Receipt {
    Accepted,
    Duplicate,
    Stale,
}

#[derive(Serialize, Deserialize)]
struct Cut {
    tick: u64,
    epoch: u64,
    images: Vec<Vec<u8>>,
    edges: BTreeSet<Dependency>,
}

#[derive(Default)]
struct Slot {
    attempt: u32,
    request: Option<[u8; 32]>,
    edits: Option<[u8; 32]>,
    result: Option<Vec<u8>>,
}

struct Round {
    horizon: u64,
    slots: Vec<Slot>,
    bytes: usize,
}

/// The consumer needs a decision based on the producer's completed
/// tick before either partition can proceed beyond that tick.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Dependency {
    pub tick: u64,
    pub producer: usize,
    pub consumer: usize,
}

pub struct Coordinator<'p> {
    studies: Vec<(&'p DynamicPlan, Realisation)>,
    limits: Limits,
    cut: Cut,
    round: Option<Round>,
}

impl<'p> Coordinator<'p> {
    pub fn new(studies: &[(&'p DynamicPlan, Realisation)], limits: Limits) -> Result<Self, Failure> {
        let tick = studies.first().ok_or(Fault::Missing)?.0.start;

        if studies.len() > limits.partitions {
            return Err(Fault::Exhausted.into());
        }

        let mut images = Vec::with_capacity(studies.len());
        let mut remaining = limits.cut_bytes;

        for &(plan, driver) in studies {
            if plan.start != tick || plan.hz != studies[0].0.hz {
                return Err(Fault::InvalidTime.into());
            }

            let image = Run::replicate(plan, &[], driver)?.checkpoint_bounded(remaining)?;

            remaining = remaining.checked_sub(image.len()).ok_or(Fault::Exhausted)?;
            images.push(image);
        }

        Ok(Self {
            studies: studies.to_vec(),
            limits,
            cut: Cut { tick, epoch: 0, images, edges: BTreeSet::new() },
            round: None,
        })
    }

    /// The caller can derive inputs for the next barrier only from this
    /// published cut. No speculative state is visible.
    pub fn read(&self, index: usize) -> Result<Run<'p>, Failure> {
        let &(plan, _) = self.studies.get(index).ok_or(Fault::Missing)?;

        Run::restore(plan, &self.cut.images[index])
    }

    pub fn tick(&self) -> u64 {
        self.cut.tick
    }

    /// Announce the next global exchange. A late discovery inside the
    /// speculative interval discards that interval immediately. Keep later
    /// exchanges and same-tick peers even if an earlier barrier arrives.
    pub fn depend(&mut self, edge: Dependency) -> Result<(), Fault> {
        if edge.tick <= self.tick() || edge.tick > 1 << 62 {
            return Err(Fault::Late);
        }

        if edge.producer >= self.studies.len() || edge.consumer >= self.studies.len() {
            return Err(Fault::Missing);
        }

        if self.cut.edges.contains(&edge) {
            return Ok(());
        }

        if self.round.as_ref().is_some_and(|r| r.horizon > edge.tick) {
            self.cancel()
        }

        if self.cut.edges.len() >= self.limits.dependencies {
            return Err(Fault::Exhausted);
        }

        self.cut.edges.insert(edge);

        Ok(())
    }

    pub fn barrier(&self) -> Option<Dependency> {
        let tick = self.tick().checked_add(1)?;

        self.cut
            .edges
            .range(Dependency { tick, producer: 0, consumer: 0 }..)
            .next()
            .copied()
    }

    /// Read these producers from the published cut and supply any resulting
    /// edits at dispatch. The exchange list survives a restart at this tick.
    pub fn exchanges(&self) -> impl Iterator<Item = Dependency> + '_ {
        self.cut.edges.iter().copied().take_while(|e| e.tick == self.tick())
    }

    /// A tighter horizon invalidates every tentative result, including
    /// replies still in transit. No partial sequence reaches the next cut.
    pub fn begin(&mut self, horizon: u64) -> Result<(), Fault> {
        if horizon <= self.cut.tick || horizon > 1 << 62 || self.barrier().is_some_and(|e| horizon > e.tick) {
            return Err(Fault::Late);
        }

        self.cut.epoch = self.cut.epoch.checked_add(1).ok_or(Fault::Exhausted)?;

        self.round = Some(Round {
            horizon,
            bytes: 0,
            slots: std::iter::repeat_with(Slot::default).take(self.studies.len()).collect(),
        });

        Ok(())
    }

    pub fn cancel(&mut self) {
        self.round = None
    }

    /// Resubmission after loss fences off the previous worker. An input
    /// change requires beginning another epoch, even at the same horizon.
    pub fn dispatch(&mut self, index: usize, changes: &[Change]) -> Result<Vec<u8>, Fault> {
        let round = self.round.as_mut().ok_or(Fault::Cancellation)?;
        let slot = round.slots.get_mut(index).ok_or(Fault::Missing)?;

        if slot.result.is_some() {
            return Err(Fault::Duplicate);
        }

        if slot.attempt >= self.limits.attempts {
            return Err(Fault::Exhausted);
        }

        let patch = wire::changes(changes, self.limits.message_bytes)?;

        if slot.edits.is_some_and(|id| id != patch) {
            return Err(Fault::Conflict);
        }

        let bytes = wire::encode(
            wire::JOB,
            &Request {
                index,
                epoch: self.cut.epoch,
                horizon: round.horizon,
                attempt: slot.attempt + 1,
                image: &self.cut.images[index],
                changes: changes.to_vec(),
            },
            self.limits.message_bytes,
        )?;

        slot.request = Some(Sha256::digest(&bytes).into());
        slot.edits = Some(patch);
        slot.attempt += 1;

        Ok(bytes)
    }

    pub fn receive(&mut self, bytes: &[u8]) -> Result<Receipt, Failure> {
        let result: Response<'_> = wire::decode(wire::REPLY, bytes, self.limits.message_bytes)?;

        let Some(round) = &mut self.round else {
            return Ok(Receipt::Stale);
        };

        let slot = round.slots.get_mut(result.index).ok_or(Fault::Missing)?;

        if slot.request != Some(result.request) {
            return Ok(Receipt::Stale);
        }

        if let Some(old) = &slot.result {
            if old != result.image {
                return Err(Fault::Conflict.into());
            }

            return Ok(Receipt::Duplicate);
        }

        let total = round
            .bytes
            .checked_add(result.image.len())
            .filter(|&n| n <= self.limits.cut_bytes)
            .ok_or(Fault::Exhausted)?;

        let (plan, driver) = self.studies[result.index];

        let mut restored = Run::restore(plan, result.image)?;

        if restored.realisation() != driver {
            return Err(Fault::Revision.into());
        }

        if !restored.complete_through(round.horizon) {
            return Err(Fault::InvalidTime.into());
        }

        slot.result = Some(result.image.to_vec());
        round.bytes = total;

        Ok(Receipt::Accepted)
    }

    /// The dependency owner certifies that all inbound influences through
    /// this tick are known. Withhold the cut if any predecessor lags.
    pub fn publish(&mut self, safe_through: u64) -> Result<(), Fault> {
        let round = self.round.as_ref().ok_or(Fault::Cancellation)?;

        if round.horizon > safe_through {
            return Err(Fault::Late);
        }

        if round.slots.iter().any(|s| s.result.is_none()) {
            return Err(Fault::Unresolved);
        }

        let round = self.round.take().unwrap();

        for (dst, s) in self.cut.images.iter_mut().zip(round.slots) {
            *dst = s.result.unwrap()
        }

        self.cut.tick = round.horizon;

        while self.cut.edges.first().is_some_and(|e| e.tick < round.horizon) {
            self.cut.edges.pop_first();
        }

        Ok(())
    }

    /// Save a consistent cut even during speculation. Recovery discards
    /// the unfinished epoch. Reissue dependencies from the last durable cut.
    pub fn checkpoint(&self) -> Result<Vec<u8>, Fault> {
        wire::encode(wire::CUT, &self.cut, wire::capacity(self.limits))
    }

    pub fn restore(studies: &[(&'p DynamicPlan, Realisation)], limits: Limits, bytes: &[u8]) -> Result<Self, Failure> {
        if studies.is_empty() || studies.len() > limits.partitions {
            return Err(Fault::Exhausted.into());
        }

        let cut: Cut = wire::decode(wire::CUT, bytes, wire::capacity(limits))?;

        if cut.edges.len() > limits.dependencies
            || cut.edges.iter().any(|e| {
                e.tick < cut.tick || e.tick > 1 << 62 || e.producer >= studies.len() || e.consumer >= studies.len()
            })
        {
            return Err(Fault::Checkpoint.into());
        }

        if cut.images.len() != studies.len() {
            return Err(Fault::Revision.into());
        }

        let mut remaining = limits.cut_bytes;

        for (&(plan, driver), image) in studies.iter().zip(&cut.images) {
            remaining = remaining.checked_sub(image.len()).ok_or(Fault::Exhausted)?;

            let mut r = Run::restore(plan, image)?;

            if plan.hz != studies[0].0.hz
                || plan.start != studies[0].0.start
                || r.realisation() != driver
                || r.tick() != cut.tick
                || (cut.tick != plan.start && !r.complete_through(cut.tick))
            {
                return Err(Fault::Revision.into());
            }
        }

        Ok(Self {
            studies: studies.to_vec(),
            limits,
            cut,
            round: None,
        })
    }
}

/// A worker process may keep its own compatible prepared kernels. Driver
/// addresses, work limits and publication remain with the runtime.
pub fn execute(
    plan: &DynamicPlan,
    kernels: &mut impl Kernels,
    limits: Limits,
    bytes: &[u8],
    cancelled: impl Fn() -> bool,
) -> Result<Vec<u8>, Failure> {
    let request: Request<'_> = wire::decode(wire::JOB, bytes, limits.message_bytes)?;

    if request.index >= limits.partitions || request.attempt > limits.attempts || request.image.len() > limits.cut_bytes
    {
        return Err(Fault::Exhausted.into());
    }

    if cancelled() {
        return Err(Fault::Cancellation.into());
    }

    let mut r = Run::restore(plan, request.image)?;

    if request.horizon <= r.tick() {
        return Err(Fault::Late.into());
    }

    if !request.changes.is_empty() {
        r.edit(r.sequence(), &request.changes)?;
    }

    for _ in 0..limits.steps.min(plan.work_limit) {
        if cancelled() {
            return Err(Fault::Cancellation.into());
        }

        let progress = r.try_step(request.horizon, kernels, |_| {
            if cancelled() {
                Err(Fault::Cancellation)
            } else {
                Ok(())
            }
        })?;

        if progress == Progress::Complete {
            break;
        }
    }

    if !r.complete_through(request.horizon) {
        return Err(Fault::Exhausted.into());
    }

    let image = r.checkpoint_bounded(limits.cut_bytes.min(limits.message_bytes))?;

    let result = Response {
        request: Sha256::digest(bytes).into(),
        index: request.index,
        image: &image,
    };

    Ok(wire::encode(wire::REPLY, &result, limits.message_bytes)?)
}
