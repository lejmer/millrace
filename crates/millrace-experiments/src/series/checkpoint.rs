//! The economic checkpoint stays byte-identical. An optional trailer binds the
//! open period to that exact cut, including archive seals and observation identity.
use super::{Accumulator, Fault, Plan, Run, Stream};
use bincode::Options;
use millrace_diagnostics::dynamics::Failure;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const TAG: &[u8; 8] = b"MRPERIOD";
const FOOTER: usize = 48;

impl Stream<'_> {
    pub fn checkpoint(&self, run: &Run<'_>) -> Result<Vec<u8>, Fault> {
        if self.failed
            || self.selection.is_some()
            || self.sequence != run.sequence()
            || self.plan.digest != run.plan().digest
        {
            return Err(Fault::Revision);
        }

        let mut bytes = run.checkpoint()?;
        let offset = bytes.len();

        let data = (
            self.plan.identity()?,
            self.sequence,
            self.coverage.next,
            self.coverage.covered_until,
            &self.accumulators,
            &self.activations,
        );

        let codec = bincode::DefaultOptions::new();
        let n = codec.serialized_size(&data).map_err(|_| Fault::Checkpoint)?;

        bytes.try_reserve_exact(n as usize + FOOTER).map_err(|_| Fault::Exhausted)?;
        codec.serialize_into(&mut bytes, &data).map_err(|_| Fault::Checkpoint)?;

        // The runtime verifies its own image digest during restore.
        let seal = Sha256::digest(&bytes[offset - 32..]);

        bytes.extend_from_slice(&seal);
        bytes.extend_from_slice(&n.to_le_bytes());
        bytes.extend_from_slice(TAG);

        Ok(bytes)
    }
}

type Saved = ([u8; 32], u64, u64, u64, Vec<Accumulator>, BTreeMap<usize, u64>);

impl Plan {
    fn identity(&self) -> Result<[u8; 32], Fault> {
        let mut digest = Sha256::new();

        bincode::serialize_into(&mut digest, &self.ir).map_err(|_| Fault::Revision)?;

        Ok(digest.finalize().into())
    }

    /// The caller selects the ordinary or archived economic restore path.
    pub fn restore<'a>(
        &self,
        bytes: &[u8],
        restore: impl FnOnce(&[u8]) -> Result<Run<'a>, Failure>,
    ) -> Result<(Run<'a>, Stream<'_>), Failure> {
        if !bytes.ends_with(TAG) {
            let run = restore(bytes)?;
            let stream = self.stream(&run, true)?;

            return Ok((run, stream));
        }

        let end = bytes.len().checked_sub(FOOTER).ok_or(Fault::Checkpoint)?;
        let n = u64::from_le_bytes(bytes[end + 32..end + 40].try_into().unwrap());

        let offset = end
            .checked_sub(usize::try_from(n).map_err(|_| Fault::Checkpoint)?)
            .filter(|&i| i >= 72)
            .ok_or(Fault::Checkpoint)?;

        if Sha256::digest(&bytes[offset - 32..end])[..] != bytes[end..end + 32] {
            return Err(Fault::Checkpoint.into());
        }

        let (identity, sequence, next, frontier, accumulators, activations): Saved = bincode::DefaultOptions::new()
            .with_limit(n)
            .deserialize(&bytes[offset..end])
            .map_err(|_| Fault::Checkpoint)?;

        if identity != self.identity()? || accumulators.len() != self.kinds.len() {
            return Err(Fault::Revision.into());
        }

        let run = restore(&bytes[..offset])?;
        let start = run.plan().start;

        if sequence != run.sequence()
            || !(run.tick()..=run.tick() + 1).contains(&frontier)
            || next < (frontier - start) / self.ir.period
            || next > (run.tick() + 1 - start).div_ceil(self.ir.period)
        {
            return Err(Fault::Checkpoint.into());
        }

        let mut stream = self.stream(&run, true)?;

        stream.coverage.first = next;
        stream.coverage.next = next;
        stream.coverage.covered_until = frontier;
        stream.accumulators = accumulators;
        stream.activations = activations;

        Ok((run, stream))
    }
}
