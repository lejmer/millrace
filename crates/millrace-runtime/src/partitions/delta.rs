//! Encode a few long unchanged regions of a trusted checkpoint. No
//! dependence on the snapshot schema. Missed matches only cost bandwidth.
use super::Fault;
use serde::{Deserialize, Serialize};

const BLOCK: usize = 256;
const REGIONS: usize = 16;

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Region<'a> {
    literal: &'a [u8],
    offset: usize,
    len: usize,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Delta<'a> {
    #[serde(borrow)]
    regions: [Option<Region<'a>>; REGIONS],
    tail: &'a [u8],
}

impl<'a> Delta<'a> {
    /// Probe one anchor per block, allowing nearby insertions or removals
    /// (e.g. a longer history before the trace). Extend exact matches only.
    pub fn between(base: &[u8], next: &'a [u8]) -> Option<Self> {
        let mut regions = [None; REGIONS];
        let mut cursor = 0;
        let mut start = 0;
        let mut slot = 0;

        while slot < REGIONS && next.len() - cursor >= BLOCK {
            let from = cursor.saturating_sub(BLOCK);
            let end = (cursor + 2 * BLOCK).min(base.len());

            if from >= end {
                break;
            }

            let anchor = &next[cursor..cursor + BLOCK];

            let Some(found) = base[from..end].windows(BLOCK).position(|w| w == anchor) else {
                cursor += BLOCK;
                continue;
            };

            let offset = from + found;
            let mut len = BLOCK;

            while next.len() - cursor - len >= BLOCK
                && base.get(offset + len..offset + len + BLOCK) == Some(&next[cursor + len..cursor + len + BLOCK])
            {
                len += BLOCK;
            }

            regions[slot] = Some(Region { literal: &next[start..cursor], offset, len });
            slot += 1;
            cursor += len;
            start = cursor;
        }

        (slot != 0).then_some(Self { regions, tail: &next[start..] })
    }

    pub fn matches(&self, base: &[u8], mut expected: &[u8]) -> bool {
        for r in self.regions.iter().flatten() {
            if r.len == 0 || r.offset > base.len() || r.len > base.len() - r.offset {
                return false;
            }

            let copied = &base[r.offset..r.offset + r.len];

            let Some(rest) = expected.strip_prefix(r.literal).and_then(|bytes| bytes.strip_prefix(copied)) else {
                return false;
            };

            expected = rest;
        }

        expected == self.tail
    }

    pub fn expand(&self, base: &[u8], limit: usize) -> Result<Vec<u8>, Fault> {
        let mut size = self.tail.len();

        for r in self.regions.iter().flatten() {
            if r.len == 0 || r.offset > base.len() || r.len > base.len() - r.offset {
                return Err(Fault::Checkpoint);
            }

            size = size
                .checked_add(r.literal.len())
                .and_then(|n| n.checked_add(r.len))
                .ok_or(Fault::Exhausted)?;
        }

        if size > limit {
            return Err(Fault::Exhausted);
        }

        let mut image = Vec::with_capacity(size);

        for r in self.regions.iter().flatten() {
            image.extend_from_slice(r.literal);
            image.extend_from_slice(&base[r.offset..r.offset + r.len]);
        }

        image.extend_from_slice(self.tail);

        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_regions_round_trip_and_check_bounds_before_copying() {
        let base: Vec<_> = (0..4096u32).flat_map(u32::to_le_bytes).collect();
        let mut next = base.clone();

        next.splice(137..142, [17; 48]);
        next.drain(5000..5010);
        next.extend_from_slice(b"new observations");

        let mut patch = Delta::between(&base, &next).unwrap();

        assert_eq!(patch.expand(&base, next.len() - 1), Err(Fault::Exhausted));
        assert_eq!(patch.expand(&base, next.len()).unwrap(), next);
        assert!(patch.matches(&base, &next));
        assert!(!patch.matches(&base, &base));
        assert!(patch.regions[1].is_some());
        patch.regions[0].as_mut().unwrap().offset = usize::MAX;
        assert_eq!(patch.expand(&base, usize::MAX), Err(Fault::Checkpoint));
        assert!(Delta::between(&base, &[0xff; 900]).is_none());
    }
}
