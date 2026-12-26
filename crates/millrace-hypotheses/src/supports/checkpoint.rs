use super::{Frame, Partition, Search};
use crate::cursor;
use sha2::{Digest, Sha256};

fn fingerprint(t: &Partition, revision: [u8; 32]) -> Sha256 {
    let mut hash = Sha256::new()
        .chain_update(b"millrace.supports.v1")
        .chain_update(revision)
        .chain_update((t.width() as u64).to_le_bytes())
        .chain_update((t.rows() as u64).to_le_bytes());

    for i in 0..t.rows() {
        hash.update([u8::from(t.positive(i))]);

        for word in t.row(i) {
            hash.update(word.to_le_bytes());
        }
    }

    hash
}

impl Search {
    /// Save between visits. Keep emitted proofs separately and pin their
    /// case identities in the caller's revision.
    pub fn checkpoint(&self, revision: [u8; 32]) -> Vec<u8> {
        cursor::encode(
            fingerprint(&self.table, revision),
            &(self.visited, self.inconsistent, self.redundant, self.complete, &self.frames),
        )
    }

    /// Rebuild the masks from the active branch without revisiting
    /// completed subtrees. Use only a trusted local checkpoint.
    pub fn restore(table: Partition, revision: [u8; 32], bytes: &[u8]) -> Option<Self> {
        let (visited, inconsistent, redundant, complete, frames): (usize, usize, usize, bool, Vec<Frame>) =
            cursor::decode(fingerprint(&table, revision), bytes)?;

        if inconsistent.checked_add(redundant)? > visited
            || frames.len() > table.width()
            || frames.len() > visited
            || (complete && !frames.is_empty())
            || (!complete && frames.is_empty() && visited != 0)
        {
            return None;
        }

        let mut s = Self::new(table);

        s.visited = visited;
        s.inconsistent = inconsistent;
        s.redundant = redundant;
        s.complete = complete;

        for (depth, frame) in frames.iter().enumerate() {
            let i = frame.counter;
            let chosen = frame.next.checked_sub(1)?;

            if i >= s.table.rows()
                || s.table.positive(i)
                || chosen >= s.table.width()
                || s.excluded[chosen] != 0
                || s.table.holds(i, chosen)
                || s.path.iter().any(|&j| !s.table.holds(i, j))
            {
                return None;
            }

            // Every earlier eligible sibling has already been exhausted.
            for j in 0..chosen {
                if s.excluded[j] == 0 && !s.table.holds(i, j) {
                    s.excluded[j] = depth + 1;
                }
            }

            s.path.push(chosen);
            s.selected[chosen / 64] |= 1 << (chosen % 64);
        }

        s.frames = frames;

        Some(s)
    }
}
