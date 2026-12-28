use crate::Error;
use millrace_base::Cancellation;
use sha2::{Digest, Sha256};

/// A registry assigns permanent numeric keys. The namespace identifies
/// its issuing authority and nominal identity kind across all vintages.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Namespace(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Member {
    pub(crate) namespace: Namespace,
    pub(crate) stable: u64,
}

/// Preparation-only dictionary. Dense indices can change between captures.
/// No row or observation stores a dictionary ordinal as its economic key.
pub struct Registry {
    namespace: Namespace,
    keys: Box<[u64]>,
    digest: [u8; 32],
}

impl Registry {
    pub fn freeze(namespace: Namespace, keys: Vec<u64>, limit: usize, stop: &dyn Cancellation) -> Result<Self, Error> {
        if keys.len() > limit || keys.len() > u32::MAX as usize {
            return Err(Error::Limit);
        }

        stop.check()?;

        let mut hash = Sha256::new();

        hash.update(b"millrace identity registry");
        hash.update(namespace.0);
        hash.update((keys.len() as u64).to_le_bytes());

        for (i, key) in keys.iter().enumerate() {
            if i.is_multiple_of(4096) {
                stop.check()?;
            }

            if i > 0 && keys[i - 1] >= *key {
                return Err(Error::InvalidRegistry(i));
            }

            hash.update(key.to_le_bytes());
        }

        Ok(Self {
            namespace,
            keys: keys.into_boxed_slice(),
            digest: hash.finalize().into(),
        })
    }

    pub fn namespace(&self) -> Namespace {
        self.namespace
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        self.digest
    }

    pub fn stable(&self, local: u32) -> Option<u64> {
        self.keys.get(local as usize).copied()
    }

    pub fn local(&self, stable: u64) -> Option<u32> {
        self.keys.binary_search(&stable).ok().map(|i| i as u32)
    }
}
