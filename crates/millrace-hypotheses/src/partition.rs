use crate::{PremiseStatus, PremiseTest, SearchError};
use millrace_assumption_ir::ConstraintRole;
use millrace_expression_ir::OperandIr;
use millrace_numerics::Rational;
use millrace_symbolic_analysis::{DerivationRule, Relation, ThresholdDerivation, ThresholdDomain};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecisionCase {
    pub variable: Rational,
    pub parameter: i64,
    pub guard: bool,
}

/// A singleton when endpoints coincide, otherwise the open interval.
/// The representative is a witness, never the basis of the partition.
#[derive(Clone, Copy, Debug)]
pub struct Region<M = usize> {
    pub lower: Rational,
    pub upper: Rational,
    pub witness: DecisionCase,
    pub prediction: bool,
    pub admitted: bool,
    pub candidates: M,
}

enum Rule {
    Known(bool),
    Compare(Relation, Rational),
}

fn rule(
    proof: &ThresholdDerivation<'_, '_>,
    domain: ThresholdDomain<'_>,
    guard: bool,
    parameter: i64,
) -> Result<Rule, SearchError> {
    let mut index = 0;

    loop {
        let step = &proof.steps()[index];

        index = match step.rule {
            DerivationRule::Equivalent(i) => i,
            DerivationRule::Known(v) => return Ok(Rule::Known(v)),
            DerivationRule::Input if step.operand == OperandIr::Input(domain.variable) => {
                return Ok(Rule::Compare(
                    step.relation,
                    step.bound.at(parameter.into()).map_err(|_| SearchError::Arithmetic)?,
                ));
            }
            DerivationRule::Select { guard: g, when_true, when_false } if g == OperandIr::Input(domain.guard) => {
                if guard {
                    when_true
                } else {
                    when_false
                }
            }
            _ => return Err(SearchError::OpenStep(index)),
        };
    }
}

fn witness(a: Rational, b: Rational, limit: i64) -> Result<Rational, SearchError> {
    let r = if a == b {
        a
    } else {
        // A mediant lies strictly between distinct ordered fractions.
        let n = a.numerator().checked_add(b.numerator()).ok_or(SearchError::Arithmetic)?;
        let d = a.denominator().checked_add(b.denominator()).ok_or(SearchError::Arithmetic)?;

        Rational::new(n, d).map_err(|_| SearchError::Arithmetic)?
    };

    if r.denominator() > limit {
        return Err(SearchError::UnrepresentableRegion);
    }

    Ok(r)
}

pub(super) trait Mask {
    fn empty(count: usize) -> Self;

    fn insert(&mut self, bit: usize);
}

impl Mask for usize {
    fn empty(_: usize) -> Self {
        0
    }

    fn insert(&mut self, bit: usize) {
        *self |= 1 << bit;
    }
}

pub(super) fn partition<M: Mask>(
    proof: &ThresholdDerivation<'_, '_>,
    domain: ThresholdDomain<'_>,
    tests: &[PremiseTest],
    limit: usize,
) -> Result<Vec<Region<M>>, SearchError> {
    let width = tests.iter().filter(|t| t.role == ConstraintRole::Candidate).count();
    let mut regions = Vec::new();
    let mut cuts = Vec::new();

    for &parameter in domain.parameters {
        for guard in [false, true] {
            let rule = rule(proof, domain, guard, parameter)?;

            cuts.clear();
            cuts.extend([domain.lower, domain.upper]);
            cuts.extend(tests.iter().filter_map(PremiseTest::boundary));

            if let Rule::Compare(_, value) = rule {
                cuts.push(value)
            }

            cuts.retain(|&x| domain.lower <= x && x <= domain.upper);
            cuts.sort_unstable();
            cuts.dedup();

            let count = cuts.len() * 2 - 1;

            if count > limit - regions.len() {
                return Err(SearchError::RegionLimit);
            }

            regions.reserve(count);

            for i in 0..count {
                let lower = cuts[i / 2];
                let upper = cuts[i.div_ceil(2)];
                let variable = witness(lower, upper, domain.max_denominator)?;
                let case = DecisionCase { variable, parameter, guard };

                let prediction = match rule {
                    Rule::Known(v) => v,
                    Rule::Compare(op, bound) => op.holds(variable, bound),
                };

                let mut admitted = true;
                let mut candidates = M::empty(width);
                let mut bit = 0;

                for test in tests {
                    let satisfied = match test.status(case.into()) {
                        PremiseStatus::Satisfied | PremiseStatus::Inapplicable => true,
                        PremiseStatus::Violated => false,
                        PremiseStatus::Unknown => {
                            return Err(SearchError::UnsupportedPredicate(test.reference));
                        }
                    };

                    if test.role == ConstraintRole::Candidate {
                        if satisfied {
                            candidates.insert(bit);
                        }

                        bit += 1;
                    } else {
                        admitted &= satisfied;
                    }
                }

                regions.push(Region {
                    lower,
                    upper,
                    witness: case,
                    prediction,
                    admitted,
                    candidates,
                });
            }
        }
    }

    Ok(regions)
}
