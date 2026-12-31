//! Conservative barrier execution for independent studies and systems.
//! Plans stay resident at both ends. Only causal cuts and typed edits cross
//! the transport. Messages are for trusted workers on the same replay target.
mod delta;
mod wire;
mod worker;

pub use worker::{Resident, execute};

use crate::dynamics::Run;
use delta::Delta;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_symbols::{dynamics::Realisation, network::Change};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::BTreeSet;
use wire::{Request, Response};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub partitions: usize,
    pub dependencies: usize,
    /// Maximum combined committed image and separately the speculative image.
    pub cut_bytes: usize,
    pub message_bytes: usize,
    pub attempts: u64,
    pub steps: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Receipt {
    Accepted,
    Duplicate,
    Stale,
}

#[derive(Serialize, Deserialize)]
struct Cut<I = Vec<Vec<u8>>, E = BTreeSet<Dependency>> {
    tick: u64,
    epoch: u64,
    images: I,
    edges: E,
}

enum Payload<'a> {
    Full(&'a [u8]),
    Patch(&'a Delta<'a>),
}

#[derive(Default)]
struct Slot {
    attempt: u64,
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
        if edge.tick <= self.tick() || edge.tick > i64::MAX as u64 {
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
        if horizon <= self.cut.tick || horizon > i64::MAX as u64 || self.barrier().is_some_and(|e| horizon > e.tick) {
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
        self.request(index, changes, false)
    }

    /// The addressed Resident must still hold the previous accepted image.
    /// On a miss, retry with dispatch and the same edits.
    pub fn dispatch_cached(&mut self, index: usize, changes: &[Change]) -> Result<Vec<u8>, Fault> {
        self.request(index, changes, true)
    }

    fn request(&mut self, index: usize, changes: &[Change], cached: bool) -> Result<Vec<u8>, Fault> {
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

        let image = &self.cut.images[index];

        let (magic, image) = if cached {
            (wire::REFERENCE, Run::checkpoint_id(image))
        } else {
            (wire::JOB, image.as_slice())
        };

        let bytes = wire::encode(
            magic,
            &Request {
                index,
                epoch: self.cut.epoch,
                horizon: round.horizon,
                attempt: slot.attempt + 1,
                image,
                changes,
            },
            self.limits.message_bytes,
        )?;

        slot.request = Some(Sha256::digest(&bytes).into());
        slot.edits = Some(patch);
        slot.attempt += 1;

        Ok(bytes)
    }

    pub fn receive(&mut self, bytes: &[u8]) -> Result<Receipt, Failure> {
        if bytes.starts_with(wire::PATCH) {
            let packet: Response<Delta<'_>> = wire::decode(wire::PATCH, bytes, self.limits.message_bytes)?;

            self.accept(packet.index, packet.request, Payload::Patch(&packet.image))
        } else {
            let packet: Response<&[u8]> = wire::decode(wire::REPLY, bytes, self.limits.message_bytes)?;

            self.accept(packet.index, packet.request, Payload::Full(packet.image))
        }
    }

    fn accept(&mut self, index: usize, request: [u8; 32], payload: Payload<'_>) -> Result<Receipt, Failure> {
        let Some(round) = &mut self.round else {
            return Ok(Receipt::Stale);
        };

        let slot = round.slots.get_mut(index).ok_or(Fault::Missing)?;

        if slot.request != Some(request) {
            return Ok(Receipt::Stale);
        }

        // Fence stale attempts and compare duplicates in place. Even a
        // repeated multi-megabyte patch needs no third image allocation.
        let base = &self.cut.images[index];

        if let Some(old) = &slot.result {
            let same = match payload {
                Payload::Full(bytes) => old == bytes,
                Payload::Patch(delta) => delta.matches(base, old),
            };

            return if same {
                Ok(Receipt::Duplicate)
            } else {
                Err(Fault::Conflict.into())
            };
        }

        let image = match payload {
            Payload::Full(bytes) => Cow::Borrowed(bytes),
            Payload::Patch(delta) => Cow::Owned(delta.expand(base, self.limits.cut_bytes - round.bytes)?),
        };

        let total = round
            .bytes
            .checked_add(image.len())
            .filter(|&n| n <= self.limits.cut_bytes)
            .ok_or(Fault::Exhausted)?;

        let (plan, driver) = self.studies[index];

        let mut restored = Run::restore(plan, &image)?;

        if restored.realisation() != driver {
            return Err(Fault::Revision.into());
        }

        if !restored.complete_through(round.horizon) {
            return Err(Fault::InvalidTime.into());
        }

        slot.result = Some(image.into_owned());
        round.bytes = total;

        Ok(Receipt::Accepted)
    }

    /// The dependency owner certifies that all inbound influences through
    /// this tick are known. Withhold the cut if any predecessor lags.
    pub fn publish(&mut self, safe_through: u64) -> Result<(), Fault> {
        self.ready(safe_through)?;
        self.commit();

        Ok(())
    }

    /// Supply the exact candidate checkpoint to a trusted durable store.
    /// On error the same round is still ready for retry. The store must
    /// replace its cut atomically and acknowledge only after durability.
    pub fn publish_with(
        &mut self,
        safe_through: u64,
        persist: impl FnOnce(&[u8]) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        let round = self.ready(safe_through)?;

        // Serialize the same field order and sequences as Cut. Borrow all
        // image payloads, avoiding an extra copy of the largest data.
        let images: Vec<_> = round.slots.iter().map(|s| s.result.as_deref().unwrap()).collect();

        let edges: Vec<_> = self
            .cut
            .edges
            .range(Dependency { tick: round.horizon, producer: 0, consumer: 0 }..)
            .collect();

        let candidate = Cut {
            tick: round.horizon,
            epoch: self.cut.epoch,
            images,
            edges,
        };

        let bytes = wire::encode(wire::CUT, &candidate, wire::capacity(self.limits))?;

        persist(&bytes)?;
        self.commit();

        Ok(())
    }

    fn ready(&self, safe_through: u64) -> Result<&Round, Fault> {
        let round = self.round.as_ref().ok_or(Fault::Cancellation)?;

        if round.horizon > safe_through {
            return Err(Fault::Late);
        }

        if round.slots.iter().any(|s| s.result.is_none()) {
            return Err(Fault::Unresolved);
        }

        Ok(round)
    }

    fn commit(&mut self) {
        let round = self.round.take().unwrap();

        for (dst, s) in self.cut.images.iter_mut().zip(round.slots) {
            *dst = s.result.unwrap()
        }

        self.cut.tick = round.horizon;

        while self.cut.edges.first().is_some_and(|e| e.tick < round.horizon) {
            self.cut.edges.pop_first();
        }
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
                e.tick < cut.tick
                    || e.tick > i64::MAX as u64
                    || e.producer >= studies.len()
                    || e.consumer >= studies.len()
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
