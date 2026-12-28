//! A temporary read-only index for long runs of integral membership
//! probes. A full bucket with an overflow always falls back to the
//! authoritative collection on a miss. No probing loops or tombstones.
#[derive(Clone, Copy, Default)]
struct Bucket {
    keys: [u64; 4],
    used: u8,
}

pub struct Packed {
    buckets: Vec<Bucket>,
}

// The same wrapping operations are used on a scalar tail and a block.
// Fold both halves independently so consecutive small ordinals and
// fixed-point values spaced by powers of two use the whole table.
fn mix(value: u64) -> u32 {
    let a = value as u32;
    let b = (value >> 32) as u32;
    let x = a.wrapping_mul(0x9e37_79b1) ^ b.wrapping_mul(0x85eb_ca77);

    x ^ (x >> 16)
}

#[inline(never)]
fn hashes(values: &[u64; 8]) -> [u32; 8] {
    values.map(mix)
}

#[inline(never)]
fn matches(items: &[u64; 8], heads: &[u64; 8]) -> [u64; 8] {
    std::array::from_fn(|i| u64::from(items[i] == heads[i]))
}

impl Packed {
    pub fn new(keys: usize) -> Option<Self> {
        let n = keys.div_ceil(2).max(1).checked_next_power_of_two()?;

        if n > 1 << 18 {
            return None;
        }

        let mut buckets = Vec::new();

        buckets.try_reserve_exact(n).ok()?;
        buckets.resize(n, Bucket::default());

        Some(Self { buckets })
    }

    pub fn insert(&mut self, value: u64) {
        let mask = self.buckets.len() - 1;
        let bucket = &mut self.buckets[mix(value) as usize & mask];

        if bucket.used == 0 {
            bucket.keys.fill(value);
        } else if let Some(slot) = bucket.keys.get_mut(bucket.used as usize) {
            *slot = value;
        }

        bucket.used = (bucket.used + 1).min(5);
    }

    pub fn probe(&self, values: [u64; 8]) -> [Option<bool>; 8] {
        let hashes = hashes(&values);
        let mask = self.buckets.len() - 1;

        let heads = hashes.map(|h| self.buckets[h as usize & mask].keys[0]);
        let same = matches(&values, &heads);

        std::array::from_fn(|i| {
            let item = values[i];
            let bucket = &self.buckets[hashes[i] as usize & mask];

            let [_, b, c, d] = bucket.keys;

            if (same[i] != 0 && bucket.used != 0) || (bucket.used > 1 && ((b == item) | (c == item) | (d == item))) {
                Some(true)
            } else if bucket.used <= 4 {
                Some(false)
            } else {
                None
            }
        })
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.buckets.capacity() * size_of::<Bucket>()
    }
}
