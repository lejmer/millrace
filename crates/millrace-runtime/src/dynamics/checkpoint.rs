//! Exact replay on the same arithmetic target. The manifest is supplied independently.
use super::{
    Batch, Run, Snapshot, Solver,
    archive::{Archive, Seal},
    decode::Pending,
};
use bincode::Options;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_stochastic::CustomLaw;
use millrace_symbols::dynamics::{Delivery, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const MAGIC: &[u8; 8] = b"MRDYN005";
// Preserve the ordinary image byte-for-byte. An external cut additionally
// requires live trade IDs and one verified settlement frontier per venue.
const ARCHIVED: &[u8; 8] = b"MRDYNARC";

/// Bind only selected adapters in plan order. Registry order and unused
/// providers have no effect on a replay. Ordinary images keep their identity.
pub(super) fn providers(solver: &Solver<'_>, clocks: Option<&super::clocks::Book<'_>>) -> Option<[u8; 32]> {
    let processes = solver.providers().map(|(i, key)| (0_u8, i, key));
    let renewals = clocks.into_iter().flat_map(|book| book.providers()).map(|(i, key)| (1, i, key));
    let mut digest = None;

    for (kind, index, key) in processes.chain(renewals) {
        let hash = digest.get_or_insert_with(Sha256::new);

        hash.update([kind]);
        hash.update((index as u64).to_le_bytes());
        hash.update(key);
    }

    digest.map(|hash| hash.finalize().into())
}

fn identity(plan: &DynamicPlan, providers: Option<[u8; 32]>) -> [u8; 32] {
    match providers {
        None => plan.digest,
        Some(key) => Sha256::new().chain_update(plan.digest).chain_update(key).finalize().into(),
    }
}

// The decoder caps initial reservation for untrusted lengths. Subsequent
// geometric growth can leave almost another entire log in spare capacity.
// Trim only large excesses after validation, without touching small inboxes.
pub(super) fn trim_log<T>(log: &mut Vec<T>) {
    let spare = log.capacity() - log.len();

    if spare > log.len() / 2 && spare.saturating_mul(size_of::<T>()) >= 1024 * 1024 {
        log.shrink_to_fit();
    }
}

impl<'a> Run<'a> {
    /// Content identity of an image produced or validated by this module.
    pub(crate) fn checkpoint_id(image: &[u8]) -> &[u8] {
        &image[image.len() - 32..]
    }

    pub fn checkpoint(&self) -> Result<Vec<u8>, Fault> {
        self.checkpoint_bounded(usize::MAX)
    }

    /// Bound both the output image and the temporary pending-order index.
    /// The caller reserves space before construction of either buffer.
    pub fn checkpoint_with_budget(&self, image_limit: usize, available: usize) -> Result<Vec<u8>, Fault> {
        let scratch = self.queue.pending().len().saturating_mul(size_of::<&Delivery>());
        let limit = available.checked_sub(scratch).ok_or(Fault::Exhausted)?;

        if limit < 72 || image_limit < 72 {
            return Err(Fault::Exhausted);
        }

        self.checkpoint_bounded(limit.min(image_limit))
    }

    pub(crate) fn checkpoint_bounded(&self, limit: usize) -> Result<Vec<u8>, Fault> {
        let mut pending: Vec<_> = self.queue.pending().collect();

        pending.sort_unstable_by_key(|e| (e.at, e.id));

        self.sync_trades().map_err(|_| Fault::TradeArchive)?;

        if let Some(archive) = &self.archive {
            let live = self.market().outstanding().ok_or(Fault::Checkpoint)?;

            self.encode(ARCHIVED, (&self.data, pending, live, &archive.cuts), limit)
        } else {
            self.encode(MAGIC, (&self.data, pending), limit)
        }
    }

    fn encode(&self, magic: &[u8; 8], contents: impl serde::Serialize, limit: usize) -> Result<Vec<u8>, Fault> {
        let size = bincode::DefaultOptions::new()
            .serialized_size(&contents)
            .map_err(|_| Fault::Checkpoint)?;

        let total = usize::try_from(size)
            .ok()
            .and_then(|n| n.checked_add(72))
            .filter(|&n| n <= limit)
            .ok_or(Fault::Exhausted)?;

        let mut bytes = Vec::new();

        bytes.try_reserve_exact(total).map_err(|_| Fault::Exhausted)?;

        bytes.extend_from_slice(magic);
        bytes.extend_from_slice(&identity(self.plan, self.provider_identity()?));

        bincode::DefaultOptions::new()
            .serialize_into(&mut bytes, &contents)
            .map_err(|_| Fault::Checkpoint)?;

        let checksum = Sha256::digest(&bytes);

        bytes.extend_from_slice(&checksum);

        Ok(bytes)
    }

    pub fn restore(plan: &'a DynamicPlan, bytes: &[u8]) -> Result<Self, Failure> {
        Self::restore_with_laws(plan, bytes, &[])
    }

    pub fn restore_with_laws(plan: &'a DynamicPlan, bytes: &[u8], laws: &[&'a dyn CustomLaw]) -> Result<Self, Failure> {
        Self::restore_with_adapters(plan, bytes, laws, &[])
    }

    pub fn restore_with_adapters(
        plan: &'a DynamicPlan,
        bytes: &[u8],
        laws: &[&'a dyn CustomLaw],
        renewals: &[&'a dyn super::RenewalLaw],
    ) -> Result<Self, Failure> {
        Self::restore_inner(plan, bytes, laws, renewals, None)
    }

    pub fn restore_archived(plan: &'a DynamicPlan, bytes: &[u8], root: &Path) -> Result<Self, Failure> {
        Self::restore_inner(plan, bytes, &[], &[], Some(root))
    }

    pub fn restore_archived_with_adapters(
        plan: &'a DynamicPlan,
        bytes: &[u8],
        laws: &[&'a dyn CustomLaw],
        renewals: &[&'a dyn super::RenewalLaw],
        root: &Path,
    ) -> Result<Self, Failure> {
        Self::restore_inner(plan, bytes, laws, renewals, Some(root))
    }

    fn restore_inner(
        plan: &'a DynamicPlan,
        bytes: &[u8],
        laws: &[&'a dyn CustomLaw],
        renewals: &[&'a dyn super::RenewalLaw],
        root: Option<&Path>,
    ) -> Result<Self, Failure> {
        if bytes.len() < 72 || (&bytes[..8] != MAGIC && &bytes[..8] != ARCHIVED) {
            return Err(Fault::Checkpoint.into());
        }

        let (body, hash) = bytes.split_at(bytes.len() - 32);

        if Sha256::digest(body)[..] != *hash {
            return Err(Fault::Checkpoint.into());
        }

        if laws.is_empty() && renewals.is_empty() && body[8..40] != plan.digest {
            return Err(Fault::Revision.into());
        }

        let decoder = bincode::DefaultOptions::new()
            .with_limit((body.len() - 40) as u64)
            .reject_trailing_bytes();

        let (mut data, Pending(queue), seals) = if &body[..8] == ARCHIVED {
            type Archived = (Snapshot, Pending, Box<millrace_markets::Outstanding>, Vec<Seal>);

            let (mut snapshot, pending, live, cuts): Archived =
                decoder.deserialize(&body[40..]).map_err(|_| Fault::Checkpoint)?;

            snapshot.market.attach_outstanding(live);

            (snapshot, pending, Some(cuts))
        } else {
            let (snapshot, pending) = decoder.deserialize(&body[40..]).map_err(|_| Fault::Checkpoint)?;

            (snapshot, pending, None)
        };

        if !data.resources.valid(plan, &data.cash, &data.posted)
            || !data.market.valid(&plan.market, &data.resources)
            || data.tick < plan.start
            || data.tick > i64::MAX as u64
            || data.next < super::DeliveryOrigin::GENERATED_START
            || data.same_time > plan.batch_limit
            || plan.families.as_ref().is_some_and(|f| f.sampled) && data.realisation != plan.realisation
            || data.state.len() != plan.state_len()
            || data.cash.len() != plan.accounts.len()
            || data.posted.len() != plan.claims.len()
            || data.history.len() != plan.history_len()
            || data.flows.len() != plan.processes.len()
            || data.cash.iter().any(|&v| v < 0)
            || data.last.is_some_and(|t| t.tick > data.tick)
            || data
                .state
                .iter()
                .enumerate()
                .any(|(i, &v)| v.kind(&plan.accounts) != plan.state_info(i as u32).2.kind(&plan.accounts))
        {
            return Err(Fault::Checkpoint.into());
        }

        let valid = |e: &Delivery| {
            plan.route_ids.get(e.route as usize).is_some_and(|_| {
                let r = plan.route(e.route);

                e.occurred <= e.at.tick
                    && e.id < data.next
                    && r.fields.len() == e.fields.len()
                    && r.fields.iter().zip(e.fields.iter()).all(|(&k, v)| {
                        v.kind(&plan.accounts) == Some(k)
                            && !matches!(v, Value::Account(i) if !plan.market.live(i, e.at.tick))
                    })
            })
        };

        // The manifest authenticates the immutable schedule. A committed
        // batch consumes all of its inputs together. A prefix consumes none.
        let schedule = plan.shared_inputs();
        let inputs = schedule.unwrap_or_default();
        let cursor = inputs.partition_point(|e| Some(e.at) <= data.last);
        let inputs = &inputs[cursor..];

        if inputs.first().is_some_and(|e| e.at.tick < data.tick)
            || queue.pending().any(|e| {
                !valid(e)
                    || e.at.tick < data.tick
                    || Some(e.at) <= data.last
                    || (schedule.is_some() && e.id < super::DeliveryOrigin::GENERATED_START)
            })
        {
            return Err(Fault::Checkpoint.into());
        }

        for (i, past) in data.history.iter().enumerate() {
            if !past.iter().is_sorted_by_key(|e| (e.at, e.precedence))
                || past
                    .iter()
                    .any(|e| !valid(e) || e.route != plan.history_route(i) || Some(e.at) > data.last)
            {
                return Err(Fault::Checkpoint.into());
            }
        }

        super::network::Network::rebuild(plan, data.network.as_deref_mut(), data.tick, data.sequence)?;

        let solver = Solver::new(plan, laws, data.realisation)?;
        let clocks = super::clocks::Book::new(plan, renewals, Some(&data))?;
        let providers = providers(&solver, clocks.as_deref());

        if body[8..40] != identity(plan, providers) {
            return Err(Fault::Revision.into());
        }

        solver.validate_restored(plan, &data.flows, data.tick)?;

        if !data.trace.restore(plan.route_ids.len()) {
            return Err(Fault::Checkpoint.into());
        }

        for inbox in &mut data.history {
            let spare = inbox.capacity() - inbox.len();

            if spare > inbox.len() / 2 && spare.saturating_mul(size_of::<Delivery>()) >= 1024 * 1024 {
                inbox.shrink_to_fit();
            }
        }

        data.expirations = super::history::Expirations::rebuild(plan, &data.history);
        trim_log(&mut data.market.events);
        trim_log(&mut data.market.trades);

        let archive = match (root, seals) {
            (None, None) => None,
            (Some(path), Some(cuts)) => Some(
                Archive::open(path, plan, data.realisation, &data.market, Some(cuts))
                    .map_err(|_| Fault::TradeArchive)?,
            ),
            _ => return Err(Fault::TradeArchive.into()),
        };

        Ok(Self {
            archive,
            clocks,
            providers,
            plan,
            data,
            queue,
            inputs,
            batch: Batch::default(),
            solver,
            due: Vec::new(),
        })
    }
}
