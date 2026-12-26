use super::{Change, Fault, Limits};
use bincode::Options;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(super) const JOB: &[u8; 8] = b"MRJOB001";
pub(super) const REFERENCE: &[u8; 8] = b"MRREF001";
pub(super) const PATCH: &[u8; 8] = b"MRDIF001";
pub(super) const REPLY: &[u8; 8] = b"MRACK001";
pub(super) const CUT: &[u8; 8] = b"MRCUT001";

#[derive(Serialize, Deserialize)]
pub(super) struct Request<'a, T = Vec<Change>> {
    pub index: usize,
    pub epoch: u64,
    pub horizon: u64,
    pub attempt: u32,
    pub image: &'a [u8],
    pub changes: T,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Response<T> {
    pub index: usize,
    pub request: [u8; 32],
    pub image: T,
}

pub(super) fn capacity(limits: Limits) -> usize {
    limits
        .cut_bytes
        .saturating_add(112)
        .saturating_add(limits.dependencies.saturating_mul(27))
        .saturating_add(limits.partitions.saturating_mul(10))
}

pub(super) fn changes(v: &[Change], max: usize) -> Result<[u8; 32], Fault> {
    if v.len() > max {
        return Err(Fault::Exhausted);
    }

    let mut h = Sha256::new();

    bincode::DefaultOptions::new()
        .with_limit(max as u64)
        .serialize_into(&mut h, v)
        .map_err(|_| Fault::Exhausted)?;

    Ok(h.finalize().into())
}

pub(super) fn encode(magic: &[u8; 8], v: &impl Serialize, max: usize) -> Result<Vec<u8>, Fault> {
    let codec = bincode::DefaultOptions::new();
    let size = codec.serialized_size(v).map_err(|_| Fault::Checkpoint)?;

    if size > max.checked_sub(40).ok_or(Fault::Exhausted)? as u64 {
        return Err(Fault::Exhausted);
    }

    let mut bytes = Vec::with_capacity(size as usize + 40);

    bytes.extend_from_slice(magic);
    codec.serialize_into(&mut bytes, v).map_err(|_| Fault::Checkpoint)?;
    bytes.extend_from_slice(&Sha256::digest(&bytes));

    Ok(bytes)
}

pub(super) fn decode<'a, T: Deserialize<'a>>(magic: &[u8; 8], bytes: &'a [u8], max: usize) -> Result<T, Fault> {
    if bytes.len() > max {
        return Err(Fault::Exhausted);
    }

    if bytes.len() < 40 || !bytes.starts_with(magic) {
        return Err(Fault::Checkpoint);
    }

    let (body, digest) = bytes.split_at(bytes.len() - 32);

    if Sha256::digest(body)[..] != *digest {
        return Err(Fault::Checkpoint);
    }

    bincode::DefaultOptions::new()
        .reject_trailing_bytes()
        .with_limit(max as u64)
        .deserialize(&body[8..])
        .map_err(|_| Fault::Checkpoint)
}
