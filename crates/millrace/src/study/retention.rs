//! Admission estimates for retained evidence. Independent of logical search limits.
//! The caller reserves fixed compilation, VM and derivation scratch separately.
use super::{Case, Proof, Trial};

pub struct Retention {
    remaining: usize,
    refused: bool,
}

impl Retention {
    pub fn new(bytes: usize) -> Self {
        Self { remaining: bytes, refused: false }
    }

    pub fn refused(&self) -> bool {
        self.refused
    }

    pub fn remaining(&self) -> usize {
        self.remaining
    }

    pub(super) fn charge(&mut self, bytes: usize) -> bool {
        if let Some(left) = self.remaining.checked_sub(bytes) {
            self.remaining = left;

            true
        } else {
            self.refused = true;

            false
        }
    }

    pub(super) fn case(&mut self, row: &Case, candidates: usize) -> bool {
        // Each nonempty BTreeMap owns at least a leaf. Price spare node
        // capacity and internal links as well as payloads. Vector and
        // bit-matrix growth can reserve twice the number of used entries.
        fn map(len: usize) -> usize {
            if len == 0 {
                return 0;
            }

            416usize.saturating_add(80usize.saturating_mul(len))
        }

        fn trial(t: &Trial) -> usize {
            map(t.inputs.len()).saturating_add(map(t.outputs.len()))
        }

        let bytes = (2 * size_of::<Case>())
            .saturating_add(trial(&row.baseline))
            .saturating_add(row.treatment.as_ref().map_or(0, trial))
            .saturating_add(candidates.div_ceil(64).saturating_mul(16));

        self.charge(bytes)
    }

    pub(super) fn proof(&mut self, p: &Proof) -> bool {
        self.charge(
            (2 * size_of::<Proof>()).saturating_add(p.removals.capacity().saturating_mul(size_of::<(usize, usize)>())),
        )
    }
}
