//! Enumerate only minimal supports. A pending branch denotes every
//! superset of required using zero or more bits from optional.
mod set;

use crate::{
    DecisionCase, PremiseTest, Region, SearchError, SubsetOutcome,
    partition::{Mask, partition},
    search::{bits, checked_tests},
};
use millrace_assumption_ir::ConstraintRole;
use millrace_symbolic_analysis::{ThresholdDerivation, ThresholdDomain};
use millrace_symbols::AssumptionRef;
pub use set::CandidateSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupportBranch {
    pub required: CandidateSet,
    pub optional: CandidateSet,
}

/// A separate type prevents an interrupted traversal from being exported
/// as a complete classification. Resume by calling advance again.
pub struct MinimalSearch<'a, 'm> {
    proof: ThresholdDerivation<'a, 'm>,
    domain: ThresholdDomain<'a>,
    tests: Vec<PremiseTest>,
    regions: Vec<Region<CandidateSet>>,
    all: CandidateSet,
    count: usize,
    pending: Vec<SupportBranch>,
}

impl<'a, 'm> MinimalSearch<'a, 'm> {
    pub fn new(
        proof: ThresholdDerivation<'a, 'm>,
        domain: ThresholdDomain<'a>,
        region_limit: usize,
    ) -> Result<Self, SearchError> {
        let (tests, candidates) = checked_tests(&proof, domain)?;

        let all = CandidateSet::all(candidates);
        let regions = partition(&proof, domain, &tests, region_limit)?;

        // Each split consumes a distinct optional bit per sibling.
        let mut pending = Vec::new();

        pending.push(SupportBranch {
            required: CandidateSet::empty(candidates),
            optional: all.clone(),
        });

        Ok(Self {
            proof,
            domain,
            tests,
            regions,
            all,
            count: candidates,
            pending,
        })
    }

    pub fn proof(&self) -> &ThresholdDerivation<'a, 'm> {
        &self.proof
    }

    pub fn domain(&self) -> ThresholdDomain<'a> {
        self.domain
    }

    pub fn candidates(&self) -> impl Iterator<Item = AssumptionRef> + '_ {
        self.tests
            .iter()
            .filter(|t| t.role == ConstraintRole::Candidate)
            .map(|t| t.reference)
    }

    pub fn frontier(&self) -> &[SupportBranch] {
        &self.pending
    }

    pub fn is_complete(&self) -> bool {
        self.pending.is_empty()
    }

    /// Build a mask in the candidate order of this search.
    pub fn selection(&self, indices: impl IntoIterator<Item = usize>) -> Option<CandidateSet> {
        let mut set = CandidateSet::empty(self.count);

        for bit in indices {
            if bit >= self.count {
                return None;
            }

            set.insert(bit);
        }

        Some(set)
    }

    // Match dense propagation's lowest satisfying mask and first region.
    fn region<'r>(
        regions: &'r [Region<CandidateSet>],
        mask: &CandidateSet,
        prediction: bool,
    ) -> Option<&'r Region<CandidateSet>> {
        regions
            .iter()
            .filter(|r| r.admitted && r.prediction == prediction && r.candidates.covers(mask))
            .min_by(|a, b| a.candidates.words().iter().rev().cmp(b.candidates.words().iter().rev()))
    }

    pub fn witness(&self, mask: &CandidateSet, prediction: bool) -> Option<DecisionCase> {
        Some(Self::region(&self.regions, mask, prediction)?.witness)
    }

    pub fn outcome(&self, mask: &CandidateSet) -> Option<SubsetOutcome> {
        if !self.all.covers(mask) {
            return None;
        }

        Some(
            match (
                Self::region(&self.regions, mask, true),
                Self::region(&self.regions, mask, false),
            ) {
                (None, None) => SubsetOutcome::Empty,
                (Some(_), None) => SubsetOutcome::Entailed,
                (None, Some(_)) => SubsetOutcome::Refuted,
                _ => SubsetOutcome::Contingent,
            },
        )
    }

    // Restore each removed bit before returning, including on failure.
    fn minimal(&self, mask: &mut CandidateSet) -> bool {
        for i in 0..mask.words().len() {
            for bit in bits(mask.words()[i]) {
                let position = i * usize::BITS as usize + bit;

                mask.remove(position);

                let witness = Self::region(&self.regions, mask, false);

                mask.insert(position);

                if witness.is_none() {
                    return false;
                }
            }
        }

        true
    }

    /// Visit at most budget branches and stream fully justified support
    /// masks. The caller chooses whether to retain them. Return visits.
    pub fn advance(&mut self, budget: usize, mut emit: impl FnMut(CandidateSet)) -> usize {
        let mut visited = 0;

        while visited < budget {
            let Some(SupportBranch { mut required, mut optional }) = self.pending.pop() else {
                break;
            };

            visited += 1;

            // No extension can create an absent positive witness.
            if Self::region(&self.regions, &required, true).is_none() {
                continue;
            }

            let Some(counterexample) = Self::region(&self.regions, &required, false) else {
                if self.minimal(&mut required) {
                    emit(required);
                }

                // No strict superset of an inhabited support is minimal.
                continue;
            };

            // Every support must exclude this negative witness. Split by
            // the first added premise it fails, giving disjoint siblings.
            let failed = &counterexample.candidates;

            for (i, &covered) in failed.words().iter().enumerate() {
                for bit in bits(optional.words()[i] & !covered) {
                    let position = i * usize::BITS as usize + bit;

                    optional.remove(position);

                    let mut child = required.clone();

                    child.insert(position);
                    self.pending.push(SupportBranch { required: child, optional: optional.clone() });
                }
            }
        }

        visited
    }
}
