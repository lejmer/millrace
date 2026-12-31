//! Admission accounting for a trusted local workload. Prices are conservative
//! scheduling estimates, separate from the OS process working set.
use crate::{Reply, book::Book, fail};
use millrace_protocol::host::{Command, Target};
use std::collections::BTreeMap;

pub const DEFAULT: usize = usize::MAX;
const EXECUTOR: usize = 2 << 20;
pub(crate) const STUDY: usize = 16 << 20;

#[derive(Default)]
pub struct Budget {
    pub limit: usize,
    pub used: usize,
    models: Vec<usize>,
    live: BTreeMap<u64, usize>,
}

impl Budget {
    pub fn free(&self) -> usize {
        self.limit.saturating_sub(self.used)
    }

    pub fn check(&self, claim: usize) -> Reply<()> {
        if claim > self.free() {
            Err(fail("memory"))
        } else {
            Ok(())
        }
    }

    fn model(&self, revision: u32) -> Reply<usize> {
        self.models
            .get(revision.wrapping_sub(1) as usize)
            .copied()
            .ok_or_else(|| fail("revision"))
    }

    fn run(&self, t: Target) -> usize {
        self.live.get(&t.run).copied().unwrap_or_default()
    }

    pub fn read(&self, cmd: &Command) -> Reply<usize> {
        use Command::*;

        if self.limit == DEFAULT {
            return Ok(DEFAULT);
        }

        let scratch = match cmd {
            // Small interactive attachments and transient decoder scratch.
            StudyInputs { steps, .. } => ((256 << 20usize) + STUDY).saturating_add(steps.saturating_mul(160)),
            Study { steps, .. } => STUDY.saturating_add(steps.saturating_mul(160)),
            CompareStudies { steps, .. } => (2 * STUDY).saturating_add(steps.saturating_mul(320)),
            StudyPlan { revision, .. } | Inspect { revision } | Generate { revision, .. } => {
                self.model(*revision)?.saturating_mul(4)
            }
            Research { revision, .. } => self.model(*revision)?.saturating_add(STUDY),
            Series { target, .. } => self
                .run(*target)
                .saturating_mul(2)
                .saturating_add(self.model(target.revision)?)
                .saturating_add(2 << 20),
            Explain { target, .. } => self.run(*target).saturating_mul(2).saturating_add(self.model(target.revision)?),
            Compare { .. } => 2 << 20,
            _ => 0,
        };

        self.free().checked_sub(scratch).ok_or_else(|| fail("memory"))
    }

    pub fn grow(&mut self, run: u64, delta: usize) {
        *self.live.get_mut(&run).expect("live budget") += delta;
        self.used += delta;
    }

    pub fn release(&mut self, run: u64, last: bool) {
        self.used -= self.live.remove(&run).expect("live budget");

        if last {
            self.used -= EXECUTOR;
        }
    }
}

impl Book {
    pub fn apply(&mut self, c: Command, bytes: &[u8], recovery: crate::book::Recovery) -> Reply {
        self.growth = 0;
        use Command::*;

        let encoded = bytes.len();

        // A retryable record also keeps the original response and lookup key.
        let receipt = if bytes.starts_with(b"[") {
            4096
        } else {
            0
        };

        let audit = encoded.saturating_add(128 + receipt);

        let cost = match &c {
            Build { files, .. } | Refactor { files, .. } => {
                let source: usize = files.iter().map(|f| f.text.len()).sum();

                (64 << 10) + source.saturating_mul(32) + encoded.saturating_mul(6)
            }
            Edit { base, text, .. } => self.budget.model(*base)?.saturating_add(text.len() * 32),
            Start { revision } | Branch { target: Target { revision, .. }, .. } => {
                let mut bytes = self.budget.model(*revision)?;

                if let Branch { checkpoint, .. } = c {
                    bytes = bytes.saturating_add(self.image_size(checkpoint)?.saturating_mul(3));
                }

                bytes
            }
            _ => 0,
        };

        let model = matches!(c, Build { .. } | Refactor { .. } | Edit { .. });

        let start = match &c {
            Start { revision } => Some(*revision),
            Branch { target, .. } => Some(target.revision),
            _ => None,
        };

        let worker = if start.is_some_and(|id| !self.active(id)) {
            EXECUTOR
        } else {
            0
        };

        let extra = if model {
            encoded.saturating_mul(20)
        } else {
            0
        };

        let claim = audit.saturating_add(cost).saturating_add(worker);

        // Even a full host must be able to reclaim a live run. Release has no
        // simulation scratch and frees its reservation before we post the audit charge.
        let refund = if let Release { target, .. } = &c {
            self.budget.run(*target)
        } else {
            0
        };

        self.budget.check(claim.saturating_add(extra).saturating_sub(refund))?;

        let available = self.budget.free().saturating_sub(claim);
        let result = self.execute(c, available, recovery)?;

        self.budget.used += claim;

        if model {
            self.budget.models.push(cost);
        }

        if start.is_some() {
            self.budget.live.insert(result["target"]["run"].as_u64().unwrap(), cost);
        }

        Ok(result)
    }
}
