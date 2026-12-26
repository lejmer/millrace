//! Versioned local cursors. The digest detects accidental changes to the
//! payload, input or caller's revision. It does not authenticate a writer.
use bincode::Options;
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

pub(crate) fn encode(hash: Sha256, state: &impl Serialize) -> Vec<u8> {
    let mut bytes = bincode::serialize(state).expect("fixed cursor schema");
    let digest = hash.chain_update(&bytes).finalize();

    bytes.extend_from_slice(&digest);

    bytes
}

pub(crate) fn decode<T: DeserializeOwned>(hash: Sha256, bytes: &[u8]) -> Option<T> {
    let (payload, checksum) = bytes.split_at_checked(bytes.len().checked_sub(32)?)?;

    if &hash.chain_update(payload).finalize()[..] != checksum {
        return None;
    }

    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(payload.len() as u64)
        .reject_trailing_bytes()
        .deserialize(payload)
        .ok()
}
