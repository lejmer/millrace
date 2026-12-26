use super::{Discovery, Threshold};
use crate::cursor;
use sha2::{Digest, Sha256};

fn fingerprint(d: &Discovery, revision: [u8; 32]) -> Sha256 {
    let mut hash = Sha256::new().chain_update(b"millrace.discovery.v1").chain_update(revision);

    bincode::serialize_into(&mut hash, &(d.limit, &d.points)).expect("fixed point schema");

    hash
}

impl Discovery {
    /// Only external proposals need to travel with the domain cursor.
    /// Position is the number of earlier distinct proposals.
    pub fn checkpoint(&self, revision: [u8; 32]) -> Vec<u8> {
        let hints: Vec<_> = self
            .proposals
            .iter()
            .enumerate()
            .filter(|(_, p)| p.hint)
            .map(|(i, p)| (i, p.mechanism))
            .collect();

        cursor::encode(fingerprint(self, revision), &(self.cursor, self.duplicates, hints))
    }

    /// Restore trusted local evidence by rescoring the already evaluated
    /// domain. No model execution or empirical observations are required.
    pub fn restore(points: Vec<(i64, bool)>, limit: usize, revision: [u8; 32], bytes: &[u8]) -> Option<Self> {
        let mut d = Self::new(points, limit).ok()?;

        let (end, duplicates, hints): (usize, usize, Vec<(usize, Threshold)>) =
            cursor::decode(fingerprint(&d, revision), bytes)?;

        if end > 2 * d.points.len() || hints.len() > limit {
            return None;
        }

        for (index, hint) in hints {
            while d.attempts().len() < index && d.cursor < end {
                d.advance(1, &|| false).ok()?;
            }

            if d.attempts().len() != index {
                return None;
            }

            d.hint(hint).ok()?;

            if d.attempts().len() != index + 1 {
                return None;
            }
        }

        d.advance(end - d.cursor, &|| false).ok()?;

        if duplicates < d.duplicates {
            return None;
        }

        d.duplicates = duplicates;

        Some(d)
    }
}
