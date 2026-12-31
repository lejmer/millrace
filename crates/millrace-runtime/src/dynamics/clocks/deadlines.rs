//! A fixed roster of cursors permits a flat tournament tree. Each node
//! holds the earliest tick below it. Left-to-right traversal preserves
//! cursor order for ties without consuming anything on a failed attempt.

// Every valid tick fits a nonnegative Millrace int, so this sentinel is disjoint.
const NEVER: u64 = u64::MAX;

pub(super) struct Deadlines {
    minima: Vec<u64>,
}

impl Deadlines {
    pub fn new(count: usize) -> Option<Self> {
        let size = count.checked_next_power_of_two()?.checked_mul(2)?;
        let mut minima = Vec::new();

        minima.try_reserve_exact(size).ok()?;
        minima.resize(size, NEVER);

        Some(Self { minima })
    }

    pub fn clear(&mut self) {
        self.minima.fill(NEVER);
    }

    pub fn next(&self) -> Option<u64> {
        let tick = self.minima[1];

        (tick != NEVER).then_some(tick)
    }

    pub fn update(&mut self, index: usize, tick: Option<u64>) {
        let mut node = self.minima.len() / 2 + index;
        let mut value = tick.unwrap_or(NEVER);

        while self.minima[node] != value {
            self.minima[node] = value;

            if node == 1 {
                break;
            }

            value = value.min(self.minima[node ^ 1]);
            node /= 2;
        }
    }

    pub fn due(&self, tick: u64, out: &mut Vec<usize>) {
        out.clear();
        self.visit(1, tick, out);
    }

    fn visit(&self, node: usize, tick: u64, out: &mut Vec<usize>) {
        if self.minima[node] != tick {
            return;
        }

        let first = self.minima.len() / 2;

        if node >= first {
            out.push(node - first);
        } else {
            self.visit(node * 2, tick, out);
            self.visit(node * 2 + 1, tick, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_and_repricing_match_a_scan() {
        for n in [1, 3, 17, 128] {
            let mut reference = vec![None; n];
            let mut book = Deadlines::new(n).unwrap();
            let mut due = vec![];

            for step in 0..n * 9 {
                let slot = (step * 7) % n;
                let tick = (!step.is_multiple_of(5)).then_some((step % 4) as u64);

                reference[slot] = tick;
                book.update(slot, tick);

                let next = reference.iter().flatten().min().copied();

                assert_eq!(book.next(), next);

                if let Some(t) = next {
                    let expected: Vec<_> = reference
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &v)| (v == next).then_some(i))
                        .collect();

                    book.due(t, &mut due);
                    assert_eq!(due, expected);
                }
            }

            book.clear();
            assert_eq!(book.next(), None);
        }
    }
}
