//! Enumerate only minimal supports. A pending branch denotes every
//! superset of required using zero or more bits from optional.
use crate::{
    DecisionCase, PremiseTest, Region, SearchError, SubsetOutcome,
    partition::partition,
    search::{bits, checked_tests},
};
use millrace_assumption_ir::ConstraintRole;
use millrace_symbolic_analysis::{ThresholdDerivation, ThresholdDomain};
use millrace_symbols::AssumptionRef;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SupportBranch {
    pub required: usize,
    pub optional: usize,
}

/// A separate type prevents an interrupted traversal from being exported
/// as a complete classification. Resume by calling advance again.
pub struct MinimalSearch<'a, 'm> {
    proof: ThresholdDerivation<'a, 'm>,
    domain: ThresholdDomain<'a>,
    tests: Vec<PremiseTest>,
    regions: Vec<Region>,
    all: usize,
    pending: Vec<SupportBranch>,
}

impl<'a, 'm> MinimalSearch<'a, 'm> {
    pub fn new(
        proof: ThresholdDerivation<'a, 'm>,
        domain: ThresholdDomain<'a>,
        region_limit: usize,
    ) -> Result<Self, SearchError> {
        let (tests, candidates) = checked_tests(&proof, domain)?;
        if candidates > usize::BITS as usize {
            return Err(SearchError::SubsetLimit { candidates });
        }
        let all = 1usize
            .checked_shl(candidates as u32)
            .map_or(usize::MAX, |n| n - 1);
        let regions = partition(&proof, domain, &tests, region_limit)?;
        // Each split consumes a distinct optional bit per sibling.
        let mut pending = Vec::with_capacity(candidates.max(1));
        pending.push(SupportBranch {
            required: 0,
            optional: all,
        });
        Ok(Self {
            proof,
            domain,
            tests,
            regions,
            all,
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

    // Match dense propagation's lowest satisfying mask and first region
    // within it, including ties on guard and parameter boundaries.
    fn region(&self, mask: usize, prediction: bool) -> Option<&Region> {
        self.regions
            .iter()
            .filter(|r| r.admitted && r.prediction == prediction && r.candidates & mask == mask)
            .min_by_key(|r| r.candidates)
    }
    pub fn witness(&self, mask: usize, prediction: bool) -> Option<DecisionCase> {
        Some(self.region(mask, prediction)?.witness)
    }
    pub fn outcome(&self, mask: usize) -> Option<SubsetOutcome> {
        if mask & !self.all != 0 {
            return None;
        }
        Some(match (self.region(mask, true), self.region(mask, false)) {
            (None, None) => SubsetOutcome::Empty,
            (Some(_), None) => SubsetOutcome::Entailed,
            (None, Some(_)) => SubsetOutcome::Refuted,
            _ => SubsetOutcome::Contingent,
        })
    }

    /// Visit at most budget branches and stream fully justified support
    /// masks. The caller chooses whether to retain them. Return visits.
    pub fn advance(&mut self, budget: usize, mut emit: impl FnMut(usize)) -> usize {
        let mut visited = 0;
        while visited < budget {
            let Some(SupportBranch {
                required,
                mut optional,
            }) = self.pending.pop()
            else {
                break;
            };
            visited += 1;
            // No extension can create an absent positive witness.
            if self.region(required, true).is_none() {
                continue;
            }
            let Some(counterexample) = self.region(required, false) else {
                if bits(required).all(|bit| self.region(required ^ (1 << bit), false).is_some()) {
                    emit(required);
                }
                // No strict superset of an inhabited support is minimal.
                continue;
            };
            // Every support must exclude this negative witness. Split by
            // the first added premise it fails, giving disjoint siblings.
            for bit in bits(optional & !counterexample.candidates) {
                let add = 1 << bit;
                optional &= !add;
                self.pending.push(SupportBranch {
                    required: required | add,
                    optional,
                });
            }
        }
        visited
    }
}
