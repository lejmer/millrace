//! Finite-domain evidence. The owner pins an immutable evaluation order.
//! These conclusions apply only to the declared partition.
use millrace_base::Cancellation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evaluation {
    Contradiction,
    GuardFalse,
    Undefined,
    Unknown,
    Value(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Inconsistent,
    Unreachable,
    Entailed,
    NegationEntailed,
    Contingent,
    Open,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub visited: usize,
    pub background: usize,
    pub positive: Option<usize>,
    pub negative: Option<usize>,
    pub undefined: Option<usize>,
    pub unknown: Option<usize>,
}

pub struct Quantifier<'a> {
    domain: &'a [Evaluation],
    evidence: Evidence,
}

impl<'a> Quantifier<'a> {
    pub fn new(domain: &'a [Evaluation]) -> Self {
        Self { domain, evidence: Evidence::default() }
    }

    pub fn evidence(&self) -> Evidence {
        self.evidence
    }

    pub fn advance(&mut self, limit: usize, token: &dyn Cancellation) -> Verdict {
        let e = &mut self.evidence;

        for &case in self.domain[e.visited..].iter().take(limit) {
            if token.cancelled() {
                break;
            }

            let i = e.visited;

            e.visited += 1;

            match case {
                Evaluation::Contradiction => continue,
                Evaluation::GuardFalse => {}
                Evaluation::Undefined => {
                    e.undefined.get_or_insert(i);
                }
                Evaluation::Unknown => {
                    e.unknown.get_or_insert(i);
                }
                Evaluation::Value(true) => {
                    e.positive.get_or_insert(i);
                }
                Evaluation::Value(false) => {
                    e.negative.get_or_insert(i);
                }
            }

            e.background += 1;
        }

        if e.visited < self.domain.len() || e.unknown.is_some() || e.undefined.is_some() {
            return Verdict::Open;
        }

        match (e.positive, e.negative) {
            (None, None) if e.background == 0 && !self.domain.is_empty() => Verdict::Inconsistent,
            (None, None) => Verdict::Unreachable,
            (Some(_), None) => Verdict::Entailed,
            (None, Some(_)) => Verdict::NegationEntailed,
            _ => Verdict::Contingent,
        }
    }
}

/// A row represents one complete, admissible, defined valuation. Bits are
/// predicate truth, never a dense table indexed by all possible subsets.
#[derive(Debug)]
pub struct Partition {
    width: usize,
    words: Vec<u64>,
    outcomes: Vec<bool>,
}

impl Partition {
    pub fn new(width: usize) -> Self {
        Self { width, words: Vec::new(), outcomes: Vec::new() }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn rows(&self) -> usize {
        self.outcomes.len()
    }

    pub fn positive(&self, i: usize) -> bool {
        self.outcomes[i]
    }

    pub fn row(&self, i: usize) -> &[u64] {
        let stride = self.width.div_ceil(64);

        &self.words[i * stride..(i + 1) * stride]
    }

    pub fn holds(&self, i: usize, j: usize) -> bool {
        assert!(j < self.width);

        self.words[i * self.width.div_ceil(64) + j / 64] & (1u64 << (j % 64)) != 0
    }

    pub fn push<E>(&mut self, positive: bool, mut read: impl FnMut(usize) -> Result<bool, E>) -> Result<(), E> {
        let start = self.words.len();

        self.words.resize(start + self.width.div_ceil(64), 0);

        for j in 0..self.width {
            match read(j) {
                Ok(true) => self.words[start + j / 64] |= 1u64 << (j % 64),
                Ok(false) => {}
                Err(e) => {
                    self.words.truncate(start);

                    return Err(e);
                }
            }
        }

        self.outcomes.push(positive);

        Ok(())
    }
}
