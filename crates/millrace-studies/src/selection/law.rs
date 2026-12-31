//! Compare complete joint mass, never just sampled moments or marginals.
use super::{ActivationWorker, BTreeMap, Data, InputId, Issue, IssueKind, SourceSpan};
use millrace_numerics::{Number, Rational};
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Atom {
    Missing,
    Bool(bool),
    Variant(Arc<millrace_symbols::Variant>),
    Integer(i64),
    Ratio(Rational),
    Complex(Rational, Rational),
    Record(Vec<Atom>),
    List(Vec<Atom>),
}

impl Atom {
    fn exact(value: &Data, site: SourceSpan) -> Result<Self, Issue> {
        let elements = |fields: &[Data]| fields.iter().map(|v| Self::exact(v, site)).collect::<Result<_, _>>();

        Ok(match value {
            Data::Absent => Self::Missing,
            Data::Bool(v) => Self::Bool(*v),
            Data::Variant(v) => Self::Variant(v.clone()),
            Data::Num(Number::Int(v)) => Self::Integer(*v),
            Data::Num(Number::Ratio(v)) => Self::Ratio(*v),
            Data::Num(Number::ExactComplex(a, b)) => Self::Complex(*a, *b),
            Data::List(values) => Self::List(elements(values)?),
            Data::Record(values) => Self::Record(elements(values)?),
            _ => return Err(Issue::new(site, IssueKind::Unsupported)),
        })
    }
}

impl ActivationWorker<'_> {
    /// Compare a proposed joint law at the exact selected inputs and root
    /// order. Invalid mass and truncated enumeration cannot yield agreement.
    pub fn check_finite_law(
        &mut self,
        inputs: &BTreeMap<InputId, Data>,
        budget: usize,
        proposed: &BTreeMap<Vec<Atom>, Rational>,
        site: SourceSpan,
    ) -> Result<bool, Issue> {
        let invalid = || Issue::new(site, IssueKind::Domain);
        let zero = Rational::from(0);
        let mut total = zero;

        for &mass in proposed.values() {
            if mass <= zero {
                return Err(invalid());
            }

            total = total.checked_add(mass).map_err(|_| invalid())?;
        }

        if total != Rational::ONE {
            return Err(invalid());
        }

        let mut remaining = proposed.clone();
        let mut key = Vec::new();

        let covered = self.fold_finite(inputs, budget, true, |covered, row, weight| {
            key.clear();

            for value in row {
                key.push(Atom::exact(value, site)?);
            }

            if let Some(balance) = remaining.get_mut(&key) {
                *balance = balance.checked_sub(weight).map_err(|_| invalid())?;
            } else if weight != zero {
                *covered = false;
            }

            Ok(())
        })?;

        Ok(covered && remaining.values().all(|&mass| mass == zero))
    }
}
