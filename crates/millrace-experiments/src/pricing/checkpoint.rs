//! Bind the constant-size online reductions to both the numerical
//! experiment and the caller's evidence (inputs, policy and revision).
use super::{Fault, Moments, Run};
use bincode::Options;
use sha2::{Digest, Sha256};

type State = (u64, [Moments; 3]);

impl Run {
    /// Fixed bincode u64, six binary64 values and a 32-byte seal.
    pub const CHECKPOINT_BYTES: usize = 8 + 6 * 8 + 32;

    pub fn checkpoint(&self, evidence: &[u8; 32]) -> Result<Vec<u8>, Fault> {
        self.reduction.checkpoint(&self.identity(evidence)?)
    }

    pub fn restore(&mut self, evidence: &[u8; 32], bytes: &[u8]) -> Result<(), Fault> {
        self.reduction
            .restore(&self.identity(evidence)?, bytes, self.experiment.samples)
    }

    fn identity(&self, evidence: &[u8; 32]) -> Result<[u8; 32], Fault> {
        let mut digest = Sha256::new().chain_update(b"millrace.pricing.terminal").chain_update(evidence);

        bincode::serialize_into(&mut digest, &(self.experiment, self.rate_volatility)).map_err(|_| Fault::Revision)?;

        Ok(digest.finalize().into())
    }
}

impl super::Reduction {
    fn seal(&self, evidence: &[u8; 32], state: &[u8]) -> Result<[u8; 32], Fault> {
        Ok(Sha256::new().chain_update(evidence).chain_update(state).finalize().into())
    }

    pub fn checkpoint(&self, evidence: &[u8; 32]) -> Result<Vec<u8>, Fault> {
        let mut bytes = bincode::serialize(&(self.completed, self.stats)).map_err(|_| Fault::Checkpoint)?;
        let seal = self.seal(evidence, &bytes)?;

        bytes.extend_from_slice(&seal);

        Ok(bytes)
    }

    pub fn restore(&mut self, evidence: &[u8; 32], bytes: &[u8], samples: u64) -> Result<(), Fault> {
        let (state, expected) = bytes.split_last_chunk::<32>().ok_or(Fault::Checkpoint)?;

        if self.seal(evidence, state)? != *expected {
            return Err(Fault::Checkpoint);
        }

        let (completed, stats): State = bincode::DefaultOptions::new()
            .with_fixint_encoding()
            .reject_trailing_bytes()
            .deserialize(state)
            .map_err(|_| Fault::Checkpoint)?;

        if completed > samples || !stats.iter().all(|s| s.valid(completed)) {
            return Err(Fault::Checkpoint);
        }

        self.completed = completed;
        self.stats = stats;

        Ok(())
    }
}
