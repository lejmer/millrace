//! Enumerate minimal hitting sets of violated predicates in the negative rows.
//! Excluding earlier siblings partitions extensions without a global seen set.
mod checkpoint;

pub use millrace_assumption_solver::finite::Partition;
use millrace_base::Cancellation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub consistency: usize,
    pub removals: Vec<(usize, usize)>,
}

impl Proof {
    /// Independent replay against caller-supplied original case evaluation.
    pub fn verify(&self, t: &Partition) -> bool {
        let members = &self.removals;

        if self.consistency >= t.rows()
            || !t.positive(self.consistency)
            || members.windows(2).any(|p| p[0].0 >= p[1].0)
            || members.last().is_some_and(|&(j, _)| j >= t.width())
            || members.iter().any(|&(j, i)| {
                i >= t.rows()
                    || t.positive(i)
                    || !t.holds(self.consistency, j)
                    || t.holds(i, j)
                    || members.iter().any(|&(k, _)| j != k && !t.holds(i, k))
            })
        {
            return false;
        }

        (0..t.rows()).all(|i| t.positive(i) || members.iter().any(|&(j, _)| !t.holds(i, j)))
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Frame {
    counter: usize,
    next: usize,
}

/// An owned frontier is bound to the exact immutable input table. Stream
/// certificates to the caller, including when a slice exhausts its budget.
pub struct Search {
    table: Partition,
    path: Vec<usize>,
    selected: Vec<u64>,
    excluded: Vec<usize>,
    frames: Vec<Frame>,
    complete: bool,
    deletions: Vec<Option<usize>>,
    pub visited: usize,
    pub inconsistent: usize,
    pub redundant: usize,
}

impl Search {
    pub fn new(table: Partition) -> Self {
        let width = table.width();

        Self {
            table,
            path: vec![],
            selected: vec![0; width.div_ceil(64)],
            excluded: vec![0; width],
            frames: vec![],
            complete: false,
            deletions: vec![None; width],
            visited: 0,
            inconsistent: 0,
            redundant: 0,
        }
    }

    pub fn into_table(self) -> Partition {
        self.table
    }

    pub fn table(&self) -> &Partition {
        &self.table
    }

    pub fn complete(&self) -> bool {
        self.complete
    }

    fn descend(&mut self) {
        while let Some(frame) = self.frames.last_mut() {
            let row = frame.counter;

            while frame.next < self.table.width() {
                let j = frame.next;

                frame.next += 1;

                if self.excluded[j] == 0 && !self.table.holds(row, j) {
                    self.path.push(j);
                    self.selected[j / 64] |= 1 << (j % 64);
                    return;
                }
            }

            let depth = self.frames.len();

            self.frames.pop();

            for entry in &mut self.excluded {
                if *entry == depth {
                    *entry = 0;
                }
            }

            self.leave();
        }

        self.complete = true;
    }

    fn leave(&mut self) {
        if let Some(chosen) = self.path.pop() {
            self.excluded[chosen] = self.frames.len();
            self.selected[chosen / 64] &= !(1 << (chosen % 64));
        }
    }

    pub fn advance(&mut self, budget: usize, token: &dyn Cancellation, mut emit: impl FnMut(Proof)) {
        let result: Result<(), std::convert::Infallible> = self.try_advance(budget, token, |proof| {
            emit(proof);

            Ok(())
        });

        let Ok(()) = result;
    }

    /// A rejected certificate is retried on the next call.
    pub fn try_advance<E>(
        &mut self,
        budget: usize,
        token: &dyn Cancellation,
        mut emit: impl FnMut(Proof) -> Result<(), E>,
    ) -> Result<(), E> {
        self.enumerate(budget, token, |_, proof| emit(proof))
    }

    /// Validate certificates against the original partition before a
    /// consumer can retain, stream or checkpoint past the proposed proof.
    pub fn publish_verified<E>(
        &mut self,
        budget: usize,
        token: &dyn Cancellation,
        invalid: impl Fn() -> E,
        mut emit: impl FnMut(Proof) -> Result<(), E>,
    ) -> Result<(), E> {
        self.enumerate(budget, token, |table, proof| {
            if !proof.verify(table) {
                return Err(invalid());
            }

            emit(proof)
        })
    }

    fn enumerate<E>(
        &mut self,
        budget: usize,
        token: &dyn Cancellation,
        mut emit: impl FnMut(&Partition, Proof) -> Result<(), E>,
    ) -> Result<(), E> {
        for _ in 0..budget {
            if self.complete || token.cancelled() {
                return Ok(());
            }

            let t = &self.table;
            let mut positive = None;
            let mut counter = None;

            for &j in &self.path {
                self.deletions[j] = None;
            }

            for i in 0..t.rows() {
                if i % 256 == 0 && token.cancelled() {
                    return Ok(());
                }

                // Only zero and one missing bit can supply a witness.
                let mut single = None;
                let mut many = false;

                for (word, (&selected, &truth)) in self.selected.iter().zip(t.row(i)).enumerate() {
                    let absent = selected & !truth;

                    if absent == 0 {
                        continue;
                    }

                    if single.is_some() || !absent.is_power_of_two() {
                        many = true;
                        break;
                    }

                    single = Some(word * 64 + absent.trailing_zeros() as usize);
                }

                if many {
                    continue;
                }

                match single {
                    None if t.positive(i) => {
                        positive.get_or_insert(i);
                    }
                    None => {
                        counter.get_or_insert(i);
                    }
                    Some(k) if !t.positive(i) => {
                        self.deletions[k].get_or_insert(i);
                    }
                    _ => {}
                }
            }

            self.visited += 1;

            // A member already lacking a deletion witness can never
            // become necessary under further restrictions.
            if positive.is_none() {
                self.inconsistent += 1;
            } else if self.path.iter().any(|&j| self.deletions[j].is_none()) {
                self.redundant += 1;
            } else if let Some(counter) = counter {
                self.frames.push(Frame { counter, next: 0 });
                self.descend();
                continue;
            } else if let Some(consistency) = positive {
                let mut removals: Vec<_> = self.path.iter().copied().map(|j| (j, self.deletions[j].unwrap())).collect();

                removals.sort_unstable();

                if let Err(err) = emit(t, Proof { consistency, removals }) {
                    self.visited -= 1;

                    return Err(err);
                }
            }

            self.leave();
            self.descend();
        }

        Ok(())
    }
}
