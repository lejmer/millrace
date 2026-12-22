//! One packed mask per open scope. Keep the parent intact, then invert
//! the true subset within it on Else. The worker reuses this stack.

pub(super) fn words(lanes: usize) -> usize {
    lanes.div_ceil(64)
}

fn tail(lanes: usize) -> u64 {
    u64::MAX >> (lanes.wrapping_neg() % 64)
}

pub(super) struct Masks {
    stack: Box<[u64]>,
    stride: usize,
    depth: usize,
}

impl Masks {
    pub fn new(width: usize, depth: usize) -> Self {
        let stride = words(width);
        Self {
            stack: vec![0; stride * (depth + 1)].into_boxed_slice(),
            stride,
            depth: 0,
        }
    }

    pub fn reset(&mut self, lanes: usize) {
        self.depth = 0;
        let n = words(lanes);
        self.stack[..n].fill(u64::MAX);
        self.stack[n - 1] = tail(lanes);
    }

    pub fn enter(&mut self, lanes: usize, guard: impl Fn(usize) -> u64) {
        let base = self.depth * self.stride;
        for i in 0..words(lanes) {
            self.stack[base + self.stride + i] = self.stack[base + i] & guard(i);
        }
        self.depth += 1;
    }

    pub fn otherwise(&mut self, lanes: usize) {
        let base = self.depth * self.stride;
        for i in 0..words(lanes) {
            self.stack[base + i] = self.stack[base - self.stride + i] & !self.stack[base + i];
        }
    }

    pub fn leave(&mut self) {
        self.depth -= 1;
    }

    // Only called at control boundaries or when an error narrows the prefix.
    pub fn active(&mut self, lanes: usize) -> Active<'_> {
        let base = self.depth * self.stride;
        let bits = &mut self.stack[base..base + words(lanes)];
        *bits.last_mut().expect("nonempty prefix") &= tail(lanes);
        let full = bits[..bits.len() - 1].iter().all(|&word| word == u64::MAX)
            && bits[bits.len() - 1] == tail(lanes);
        let first = if full {
            Some(0)
        } else {
            bits.iter()
                .enumerate()
                .find(|&(_, &word)| word != 0)
                .map(|(i, word)| i * 64 + word.trailing_zeros() as usize)
        };
        Active {
            bits,
            lanes,
            full,
            first,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Active<'a> {
    bits: &'a [u64],
    pub lanes: usize,
    full: bool,
    pub first: Option<usize>,
}

impl Active<'_> {
    pub fn try_each<E>(
        self,
        mut visit: impl FnMut(usize) -> Result<(), E>,
    ) -> Result<(), (usize, E)> {
        if self.full {
            for lane in 0..self.lanes {
                visit(lane).map_err(|error| (lane, error))?;
            }
        } else {
            for (i, &word) in self.bits.iter().enumerate() {
                let mut remaining = word;
                while remaining != 0 {
                    let lane = i * 64 + remaining.trailing_zeros() as usize;
                    visit(lane).map_err(|error| (lane, error))?;
                    remaining &= remaining - 1;
                }
            }
        }
        Ok(())
    }

    pub fn each(self, mut visit: impl FnMut(usize)) {
        let Ok(()) = self.try_each(|lane| {
            visit(lane);
            Ok::<_, std::convert::Infallible>(())
        });
    }
}
