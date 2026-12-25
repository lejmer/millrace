use crate::{DecisionCase, PremiseTest, Region, partition::partition, predicate::tests};
use millrace_assumption_ir::ConstraintRole;
use millrace_diagnostics::CompileError;
use millrace_symbolic_analysis::{DomainError, ThresholdDerivation, ThresholdDomain, check_definedness};
use millrace_symbols::AssumptionRef;
use std::num::NonZeroUsize;

#[derive(Clone, Copy, Debug)]
pub struct SearchBudget {
    pub subsets: usize,
    pub regions: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchError {
    Invalid(CompileError),
    Domain(DomainError),
    MultipleOutputs,
    OpenStep(usize),
    UnsupportedPredicate(AssumptionRef),
    Arithmetic,
    UnrepresentableRegion,
    SubsetLimit {
        candidates: usize,
    },
    RegionLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubsetOutcome {
    Empty,
    Entailed,
    Refuted,
    Contingent,
}

#[derive(Clone, Copy, Default)]
struct Evidence {
    yes: Option<NonZeroUsize>,
    no: Option<NonZeroUsize>,
}

impl Evidence {
    fn outcome(self) -> SubsetOutcome {
        match (self.yes, self.no) {
            (None, None) => SubsetOutcome::Empty,
            (Some(_), None) => SubsetOutcome::Entailed,
            (None, Some(_)) => SubsetOutcome::Refuted,
            _ => SubsetOutcome::Contingent,
        }
    }
}

/// A mask is local to this analysis. Bits follow the returned candidate order.
pub struct SupportAnalysis<'a, 'model> {
    proof: ThresholdDerivation<'a, 'model>,
    domain: ThresholdDomain<'a>,
    tests: Vec<PremiseTest>,
    regions: Vec<Region>,
    subsets: Vec<Evidence>,
}

impl<'a, 'model> SupportAnalysis<'a, 'model> {
    pub fn proof(&self) -> &ThresholdDerivation<'a, 'model> {
        &self.proof
    }

    pub fn domain(&self) -> ThresholdDomain<'a> {
        self.domain
    }

    pub fn tests(&self) -> &[PremiseTest] {
        &self.tests
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub fn candidates(&self) -> impl Iterator<Item = AssumptionRef> + '_ {
        self.tests
            .iter()
            .filter(|t| t.role == ConstraintRole::Candidate)
            .map(|t| t.reference)
    }

    /// Locate a certified point or open interval in the ordered partition.
    pub fn region(&self, case: DecisionCase) -> Option<&Region> {
        if case.variable.denominator() > self.domain.max_denominator {
            return None;
        }

        let axis = |c: DecisionCase| (c.parameter, c.guard);
        let x = case.variable;

        let i = self.regions.partition_point(|r| {
            axis(r.witness) < axis(case)
                || (axis(r.witness) == axis(case) && (r.upper < x || (r.upper == x && r.lower != x)))
        });

        let r = self.regions.get(i)?;

        (axis(r.witness) == axis(case) && r.lower <= x && x <= r.upper).then_some(r)
    }

    pub fn subset_count(&self) -> usize {
        self.subsets.len()
    }

    pub fn outcome(&self, mask: usize) -> Option<SubsetOutcome> {
        self.subsets.get(mask).map(|e| e.outcome())
    }

    pub fn witness(&self, mask: usize, prediction: bool) -> Option<DecisionCase> {
        let e = self.subsets.get(mask)?;

        let id = if prediction {
            e.yes
        } else {
            e.no
        }?;

        Some(self.regions[id.get() - 1].witness)
    }

    pub fn minimal_supports(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.subset_count()).filter(|&mask| {
            self.subsets[mask].outcome() == SubsetOutcome::Entailed
                && bits(mask).all(|i| self.witness(mask ^ (1 << i), false).is_some())
        })
    }

    pub fn deletions(&self, mask: usize) -> impl Iterator<Item = (usize, DecisionCase)> + '_ {
        bits(mask).filter_map(move |i| Some((i, self.witness(mask ^ (1 << i), false)?)))
    }
}

pub(super) fn bits(mut mask: usize) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }

        let bit = mask.trailing_zeros();

        mask &= mask - 1;

        Some(bit as usize)
    })
}

/// Check totality before classifying a single subset. A budget refusal
/// leaves the entire frontier open and cannot yield a partial guarantee.
pub fn analyze_supports<'a, 'model>(
    proof: ThresholdDerivation<'a, 'model>,
    domain: ThresholdDomain<'a>,
    budget: SearchBudget,
) -> Result<SupportAnalysis<'a, 'model>, SearchError> {
    let (tests, candidates) = checked_tests(&proof, domain)?;

    let limit = SearchError::SubsetLimit { candidates };

    let count = 1usize
        .checked_shl(candidates.try_into().map_err(|_| limit)?)
        .filter(|&n| n <= budget.subsets)
        .ok_or(limit)?;

    let regions = partition(&proof, domain, &tests, budget.regions)?;

    let subsets = classify(
        candidates,
        count,
        regions
            .iter()
            .enumerate()
            .filter(|(_, r)| r.admitted)
            .map(|(i, r)| (i, r.candidates, r.prediction)),
    )?;

    Ok(SupportAnalysis { proof, domain, tests, regions, subsets })
}

pub(super) fn checked_tests(
    proof: &ThresholdDerivation<'_, '_>,
    domain: ThresholdDomain<'_>,
) -> Result<(Vec<PremiseTest>, usize), SearchError> {
    if proof.selection().dependencies().roots().len() != 1 {
        return Err(SearchError::MultipleOutputs);
    }

    check_definedness(proof, domain).map_err(SearchError::Domain)?;

    if let Some(step) = proof.open_obligations().next() {
        return Err(SearchError::OpenStep(step.step));
    }

    let tests = tests(proof, domain)?;
    let candidates = tests.iter().filter(|t| t.role == ConstraintRole::Candidate).count();

    Ok((tests, candidates))
}

fn classify(
    candidates: usize,
    count: usize,
    rows: impl IntoIterator<Item = (usize, usize, bool)>,
) -> Result<Vec<Evidence>, SearchError> {
    let limit = SearchError::SubsetLimit { candidates };
    let mut subsets = Vec::new();

    subsets.try_reserve_exact(count).map_err(|_| limit)?;
    subsets.resize(count, Evidence::default());

    for (i, mask, prediction) in rows {
        let e = subsets.get_mut(mask).ok_or(limit)?;

        let slot = if prediction {
            &mut e.yes
        } else {
            &mut e.no
        };

        if slot.is_none() {
            *slot = NonZeroUsize::new(i + 1)
        }
    }

    // A witness satisfying S also satisfies every subset of S. Propagate
    // both truth values down the subset lattice, retaining only indexes.
    for i in 0..candidates {
        let bit = 1 << i;

        for chunk in subsets.chunks_exact_mut(2 * bit) {
            let (without, with) = chunk.split_at_mut(bit);

            for (dst, src) in without.iter_mut().zip(with) {
                dst.yes = dst.yes.or(src.yes);
                dst.no = dst.no.or(src.no);
            }
        }
    }

    Ok(subsets)
}

/// Row indices refer to caller-owned cases in a complete finite partition.
pub struct SupportWitnesses {
    pub mask: usize,
    pub consistency: usize,
    pub removals: Vec<(usize, usize)>,
}

pub fn minimal_witnesses(
    candidates: usize,
    rows: impl IntoIterator<Item = (usize, bool)>,
    budget: usize,
) -> Result<Vec<SupportWitnesses>, SearchError> {
    let limit = SearchError::SubsetLimit { candidates };

    let count = 1usize
        .checked_shl(candidates.try_into().map_err(|_| limit)?)
        .filter(|n| *n <= budget)
        .ok_or(limit)?;

    let subsets = classify(
        candidates,
        count,
        rows.into_iter().enumerate().map(|(i, (mask, yes))| (i, mask, yes)),
    )?;

    let mut out = vec![];

    for (mask, entry) in subsets.iter().enumerate() {
        if entry.outcome() != SubsetOutcome::Entailed {
            continue;
        }

        let removals = bits(mask)
            .map(|i| Some((i, subsets[mask ^ (1 << i)].no?.get() - 1)))
            .collect::<Option<Vec<_>>>();

        if let Some(removals) = removals {
            out.push(SupportWitnesses {
                mask,
                consistency: entry.yes.unwrap().get() - 1,
                removals,
            })
        }
    }

    Ok(out)
}
