use super::{BoundModel, Code, E, InputId, Inputs, Issue, Q, Read, Study};
use crate::{
    BindingSource, DerivationRule as Rule, DerivationStep, OperandIr, ThresholdQuery, Unit,
    ValueType, validate_outputs,
};
use millrace_experiments::cases::{Interval, cell, numeric};
use millrace_expression_ir::Comparison;
use millrace_symbolic_analysis::derive_constrained_threshold;
use std::collections::BTreeSet;

#[derive(Debug)]
pub struct Derivation {
    pub steps: Vec<DerivationStep>,
    pub variable: InputId,
    pub parameter: Option<InputId>,
}
impl Derivation {
    pub fn complete(&self) -> bool {
        !self.steps.is_empty()
            && self.steps.iter().all(|s| match s.rule {
                Rule::Input => s.operand == OperandIr::Input(self.variable),
                Rule::Open(_) => false,
                _ => true,
            })
    }
}

pub(super) fn derive(
    model: &BoundModel,
    study: &Study,
    fixed: &Inputs,
    variable: InputId,
    budget: usize,
) -> Result<Derivation, Issue> {
    let invalid = || Issue::new(study.site, E::Existing(Code::InvalidExperiment), "");
    let target = study.target.ok_or_else(invalid)?;
    let (Read::Output(root), Comparison::AtLeast, Read::Fixed(limit)) =
        (target.left.read, target.relation, target.right.read)
    else {
        return Err(Issue::new(target.site, E::Unsupported, ""));
    };
    let minimum = numeric(cell(limit, target.site)?).ok_or_else(invalid)?;
    let selection = validate_outputs(&model.ir, &[root]).map_err(|_| invalid())?;
    if selection.dependencies().input_index(variable).is_none() || fixed.contains_key(&variable) {
        return Err(invalid());
    }
    let mut assignments = vec![];
    let mut parameter = None;
    for input in selection.resolved_inputs() {
        if let BindingSource::Column(col) = input.binding.source {
            if let Some(value) = fixed.get(&input.id) {
                assignments.push((col, (*value).into()))
            } else if input.id != variable
                && matches!(input.binding.ty, ValueType::Quantity(_))
                && parameter.replace(input.id).is_some()
            {
                return Ok(Derivation {
                    steps: vec![],
                    parameter: None,
                    variable,
                });
            }
        }
    }
    let query = ThresholdQuery {
        root,
        minimum,
        unit: Unit::Scalar,
        parameter,
    };
    let proof = derive_constrained_threshold(&selection, query, &assignments, budget, model)
        .map_err(|_| invalid())?;
    Ok(Derivation {
        steps: proof.steps().to_vec(),
        parameter,
        variable,
    })
}

/// For fixed discrete coordinates all target and premise comparisons must
/// be constant between cuts. One successful witness per nonempty cell
/// suffices under the explicit successful-evaluation condition.
pub(super) fn partition(
    model: &BoundModel,
    study: &Study,
    fixed: &Inputs,
    range: Interval,
    budget: usize,
) -> Result<Option<Vec<Q>>, Issue> {
    let proof = derive(model, study, fixed, range.id, budget)?;
    if !proof.complete() || proof.parameter.is_some() {
        return Ok(None);
    }
    let mut cuts = BTreeSet::from([range.lo, range.hi]);
    for step in &proof.steps {
        match step.rule {
            Rule::Input if step.operand == OperandIr::Input(range.id) => {
                if range.contains(step.bound.offset) {
                    cuts.insert(step.bound.offset);
                }
            }
            Rule::Known(_) | Rule::Either(..) | Rule::Both(..) | Rule::Equivalent(_) => {}
            _ => return Ok(None),
        }
    }
    for test in study
        .candidates
        .iter()
        .map(|c| &c.predicate)
        .chain(&study.filters)
        .chain(&study.guards)
        .chain(study.requirements.iter().map(|o| &o.predicate))
    {
        let (Read::Port(id), Read::Fixed(v)) = (test.left.read, test.right.read) else {
            return Ok(None);
        };
        if id == range.id {
            let Some(q) = numeric(cell(v, test.site)?) else {
                return Ok(None);
            };
            if range.contains(q) {
                cuts.insert(q);
            }
        } else if !fixed.contains_key(&id) {
            return Ok(None);
        }
    }
    let mut points = vec![];
    let mut prev: Option<Q> = None;
    for q in cuts {
        if let Some(p) = prev {
            let Ok(mid) = p.checked_add(q).and_then(|v| v.checked_div(2.into())) else {
                return Ok(None);
            };
            points.push(mid)
        }
        if range.contains(q) {
            points.push(q)
        }
        prev = Some(q)
    }
    Ok(Some(points))
}
