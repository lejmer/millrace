use super::{
    Limits,
    delta::Delta,
    wire::{self, Request, Response},
};
use crate::dynamics::{Progress, Run};
use millrace_backend::dynamics::Kernels;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use sha2::{Digest, Sha256};

/// A worker process may keep its own compatible prepared kernels. Driver
/// addresses, work limits and publication remain with the runtime.
pub fn execute(
    plan: &DynamicPlan,
    kernels: &mut impl Kernels,
    limits: Limits,
    bytes: &[u8],
    cancelled: impl Fn() -> bool,
) -> Result<Vec<u8>, Failure> {
    process(plan, kernels, limits, bytes, cancelled, None)
}

/// Optional single-image worker cache. Losing it only requires a full
/// request. A cached reply never grants the worker commit authority.
#[derive(Default)]
pub struct Resident {
    image: Vec<u8>,
}

impl Resident {
    pub fn retained_bytes(&self) -> usize {
        self.image.capacity()
    }

    pub fn execute(
        &mut self,
        plan: &DynamicPlan,
        kernels: &mut impl Kernels,
        limits: Limits,
        bytes: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<u8>, Failure> {
        process(plan, kernels, limits, bytes, cancelled, Some(self))
    }
}

fn process(
    plan: &DynamicPlan,
    kernels: &mut impl Kernels,
    limits: Limits,
    bytes: &[u8],
    cancelled: impl Fn() -> bool,
    resident: Option<&mut Resident>,
) -> Result<Vec<u8>, Failure> {
    let cached = bytes.starts_with(wire::REFERENCE);

    let magic = if cached {
        wire::REFERENCE
    } else {
        wire::JOB
    };

    let request: Request<'_> = wire::decode(magic, bytes, limits.message_bytes)?;

    let base = if cached {
        let worker = resident.as_deref().ok_or(Fault::Missing)?;

        if worker.image.is_empty() || Run::checkpoint_id(&worker.image) != request.image {
            return Err(Fault::Missing.into());
        }

        worker.image.as_slice()
    } else {
        request.image
    };

    if request.index >= limits.partitions || request.attempt > limits.attempts || base.len() > limits.cut_bytes {
        return Err(Fault::Exhausted.into());
    }

    if cancelled() {
        return Err(Fault::Cancellation.into());
    }

    let mut r = Run::restore(plan, base)?;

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

    let max = if cached {
        limits.cut_bytes
    } else {
        limits.cut_bytes.min(limits.message_bytes)
    };

    let image = r.checkpoint_bounded(max)?;

    drop(r);

    let request_id = Sha256::digest(bytes).into();
    let index = request.index;

    let response = if cached && let Some(delta) = Delta::between(base, &image) {
        wire::encode(
            wire::PATCH,
            &Response { request: request_id, index, image: delta },
            limits.message_bytes,
        )?
    } else {
        wire::encode(
            wire::REPLY,
            &Response {
                request: request_id,
                index,
                image: image.as_slice(),
            },
            limits.message_bytes,
        )?
    };

    if let Some(worker) = resident {
        worker.image = image;
    }

    Ok(response)
}
