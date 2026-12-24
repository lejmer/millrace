/// Append-only set of notice slots. Each summary bit identifies a nonempty
/// word one level below it. All levels live in one allocation, leaves first.
#[derive(Clone)]
pub(super) struct Issued {
    words: Box<[u64]>,
    leaves: usize,
}

impl Issued {
    pub(super) fn new(slots: usize) -> Self {
        let leaves = slots.div_ceil(64);
        let mut total = leaves;
        let mut width = leaves;
        while width > 1 {
            width = width.div_ceil(64);
            total += width;
        }
        Self {
            words: vec![0; total].into_boxed_slice(),
            leaves,
        }
    }

    #[inline]
    pub(super) fn insert(&mut self, mut index: usize) {
        let mut offset = 0;
        let mut width = self.leaves;
        loop {
            let word = &mut self.words[offset + index / 64];
            let empty = *word == 0;
            *word |= 1 << (index % 64);
            if !empty || width == 1 {
                return;
            }
            index /= 64;
            offset += width;
            width = width.div_ceil(64);
        }
    }

    pub(super) fn contains(&self, index: usize) -> bool {
        self.words[index / 64] & (1 << (index % 64)) != 0
    }

    /// Find a successor in at most six levels for a u32 slot domain.
    pub(super) fn next_from(&self, index: usize) -> Option<usize> {
        successor(&self.words, self.leaves, index)
    }
}

fn successor(words: &[u64], width: usize, index: usize) -> Option<usize> {
    let current = index / 64;
    if current >= width {
        return None;
    }
    let rest = words[current] & (u64::MAX << (index % 64));
    if rest != 0 {
        return Some(current * 64 + rest.trailing_zeros() as usize);
    }
    if current + 1 == width {
        return None;
    }
    let next = successor(&words[width..], width.div_ceil(64), current + 1)?;
    Some(next * 64 + words[next].trailing_zeros() as usize)
}

#[cfg(test)]
mod tests {
    use super::Issued;
    use std::collections::BTreeSet;

    #[test]
    fn successor_matches_ordered_set_across_partial_words_and_empty_subtrees() {
        for size in [0, 1, 63, 64, 65, 4095, 4096, 4097, 262145, 1_000_000] {
            let mut issued = Issued::new(size);
            let mut reference = BTreeSet::new();
            assert_eq!(issued.next_from(0), None);
            for i in (0..size).rev().step_by(7919).chain(0..size.min(130)) {
                issued.insert(i);
                reference.insert(i);
                assert_eq!(issued.next_from(i), Some(i));
            }
            for start in (0..=size).step_by(31).chain([size]) {
                assert_eq!(
                    issued.next_from(start),
                    reference.range(start..).next().copied()
                );
            }
        }
    }
}

#[cfg(test)]
mod comparison {
    use super::Issued;
    use std::{cmp::Reverse, collections::BinaryHeap, hint::black_box, time::Instant};

    // Give the sparse alternative its exact future peak. Measure one complete
    // activation and ordered drain, excluding model, ledger and retry work.
    #[test]
    #[ignore = "release measurement of conditional scheduling indexes"]
    fn compare_notice_indexes() {
        const H: usize = 1_000_000;
        for q in [0, 2, 10_000, 100_000, H] {
            let input: Vec<_> = (0..q)
                .map(|i| (i as u64 * 7919 % H as u64) as u32)
                .collect();
            let mut sorted = input.clone();
            sorted.sort_unstable();
            let mut heap_times = [0.; 7];
            let mut bitmap_times = [0.; 7];
            let mut heap_bytes = 0;
            let mut bitmap_bytes = 0;
            for sample in 0..8 {
                let start = Instant::now();
                let mut heap = BinaryHeap::with_capacity(q);
                for &i in black_box(&input) {
                    heap.push(Reverse(i));
                }
                for &expected in &sorted {
                    assert_eq!(heap.pop(), Some(Reverse(expected)));
                }
                heap_bytes = black_box(&heap).capacity() * size_of::<u32>();
                let heap_time = start.elapsed().as_secs_f64() * 1e6;

                let start = Instant::now();
                let mut issued = Issued::new(H);
                for &i in black_box(&input) {
                    issued.insert(i as usize);
                }
                let mut cursor = 0;
                for &expected in &sorted {
                    let index = issued.next_from(cursor).unwrap();
                    assert_eq!(index, expected as usize);
                    cursor = index + 1;
                }
                bitmap_bytes = size_of_val(&*black_box(&issued).words);
                let bitmap_time = start.elapsed().as_secs_f64() * 1e6;
                if sample > 0 {
                    heap_times[sample - 1] = heap_time;
                    bitmap_times[sample - 1] = bitmap_time;
                }
            }
            heap_times.sort_by(f64::total_cmp);
            bitmap_times.sort_by(f64::total_cmp);
            println!(
                "q={q} heap={heap_bytes} bitmap={bitmap_bytes} heap_us={heap_times:.2?} bitmap_us={bitmap_times:.2?}"
            );
        }
    }
}
