//! Case production and paired comparisons for static studies.
use millrace_core::{InputId, RootId};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_model_ir::study::{Arm, Producer, Read, Study, Term, Test};
use millrace_numerics::Rational as Q;
use millrace_runtime::Cell;
use millrace_source::SourceSpan;
use millrace_symbols::ScalarValue as V;
use std::collections::BTreeMap as Map;

pub type Inputs = Map<InputId, Cell>;
pub type Outputs = Map<RootId, Cell>;

pub fn cell(v: V, site: SourceSpan) -> Result<Cell, Issue> {
    Ok(match v {
        V::Boolean(x) => Cell::Bool(x),
        V::Integer(n) => Cell::Int(n),
        V::Ratio { numerator, denominator } => {
            Cell::Ratio(Q::new(numerator, denominator).map_err(|_| Issue::new(site, E::Domain))?)
        }
    })
}

pub fn numeric(v: Cell) -> Option<Q> {
    match v {
        Cell::Int(i) => Some(i.into()),
        Cell::Ratio(q) => Some(q),
        _ => None,
    }
}

pub struct Cases {
    pub fixed: Inputs,
    pub treatment: Inputs,
    axes: Vec<(InputId, Vec<Cell>)>,
    pub interval: Option<Interval>,
    pub count: usize,
}

#[derive(Clone, Copy)]
pub struct Interval {
    pub id: InputId,
    pub lo: Q,
    pub hi: Q,
    pub inclusive: bool,
}

impl Interval {
    pub fn contains(self, x: Q) -> bool {
        x >= self.lo && (x < self.hi || self.inclusive && x == self.hi)
    }

    pub fn middle(self) -> Option<Q> {
        self.lo.checked_add(self.hi).ok()?.checked_div(2.into()).ok()
    }
}

impl Cases {
    pub fn build(study: &Study, limit: usize) -> Result<Self, Issue> {
        if let Some(site) = study.origins.mismatch(study) {
            return Err(Issue::new(
                site,
                E::Existing(millrace_diagnostics::DiagnosticCode::RequirementViolated),
            ));
        }

        let mut out = Self {
            fixed: Map::new(),
            treatment: Map::new(),
            axes: vec![],
            interval: None,
            count: 1,
        };

        for (&id, (p, at)) in &study.producers {
            let site = *at;
            let too_many = || Issue::new(site, E::ResourceLimit);

            let axis = match p {
                Producer::Observation { query, evidence } => {
                    if let Some(reading) = evidence {
                        if !std::sync::Arc::ptr_eq(query, &reading.query) && query != &reading.query
                            || reading.observations.iter().any(|row| {
                                row.available > query.decision
                                    || query.partition.as_ref().is_some_and(|p| !(p.start..p.end).contains(&row.event))
                            })
                        {
                            return Err(Issue::new(
                                site,
                                E::Existing(millrace_diagnostics::DiagnosticCode::RequirementViolated),
                            )
                            .with_related(reading.query.source.site));
                        }

                        out.fixed.insert(id, cell(reading.value, site)?);
                    }

                    continue;
                }
                Producer::Fixed(v) => {
                    out.fixed.insert(id, cell(*v, site)?);
                    continue;
                }
                Producer::Intervention { baseline, treatment } => {
                    out.fixed.insert(id, cell(*baseline, site)?);
                    out.treatment.insert(id, cell(*treatment, site)?);
                    continue;
                }
                Producer::Set(v) => v.iter().map(|x| cell(*x, site)).collect::<Result<Vec<_>, _>>()?,
                Producer::Interval { lo: V::Integer(lo), hi: V::Integer(hi), inclusive } => {
                    let n = (i128::from(*hi) - i128::from(*lo) + i128::from(*inclusive)).max(0);

                    if n > limit as i128 {
                        return Err(too_many());
                    }

                    (0..n).map(|k| Cell::Int((i128::from(*lo) + k) as i64)).collect()
                }
                Producer::Interval { lo, hi, inclusive } => {
                    let value = |v| numeric(cell(v, site)?).ok_or_else(|| Issue::new(site, E::TypeMismatch));

                    let interval = Interval {
                        id,
                        lo: value(*lo)?,
                        hi: value(*hi)?,
                        inclusive: *inclusive,
                    };

                    if !interval.contains(interval.lo) {
                        out.count = 0
                    }

                    if out.interval.replace(interval).is_some() {
                        return Err(Issue::new(site, E::Unsupported));
                    }

                    continue;
                }
            };

            out.count = out.count.checked_mul(axis.len()).filter(|n| *n <= limit).ok_or_else(too_many)?;
            out.axes.push((id, axis));
        }

        Ok(out)
    }

    pub fn point(&self, mut index: usize) -> Inputs {
        assert!(index < self.count);

        let mut values = self.fixed.clone();

        for (id, axis) in self.axes.iter().rev() {
            values.insert(*id, axis[index % axis.len()]);
            index /= axis.len();
        }

        values
    }
}

#[derive(Debug)]
pub struct Trial {
    pub inputs: Inputs,
    pub outputs: Outputs,
}

impl Trial {
    pub fn read(&self, r: Read, site: SourceSpan) -> Result<Cell, Issue> {
        match r {
            Read::Port(i) => self.inputs.get(&i).copied(),
            Read::Output(i) => self.outputs.get(&i).copied(),
            Read::Fixed(v) => return cell(v, site),
        }
        .ok_or_else(|| Issue::new(site, E::Missing))
    }
}

#[derive(Debug)]
pub struct Case {
    pub baseline: Trial,
    pub treatment: Option<Trial>,
}

impl Case {
    pub fn test(&self, t: Test) -> Result<bool, Issue> {
        let read = |term: Term| {
            let trial = if term.arm == Arm::Treatment {
                self.treatment.as_ref().ok_or_else(|| Issue::new(t.site, E::Missing))?
            } else {
                &self.baseline
            };

            trial.read(term.read, t.site)
        };

        let (a, b) = (read(t.left)?, read(t.right)?);

        if let (Cell::Bool(u), Cell::Bool(v)) = (a, b) {
            return Ok(t.relation.holds(u, v));
        }

        let num = |x| numeric(x).ok_or_else(|| Issue::new(t.site, E::TypeMismatch));

        Ok(t.relation.holds(num(a)?, num(b)?))
    }
}
