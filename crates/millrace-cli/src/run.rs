use crate::{
    command::Binding,
    driver::{Result, backend},
};
use millrace::{BoundModel, Cell, ModelProgram};
use millrace_diagnostics::{Issue, IssueKind};
use millrace_source::SourceSpan;
use std::collections::BTreeSet;
use std::io::Write;

pub fn model(
    m: &BoundModel,
    site: SourceSpan,
    args: Option<&[Binding]>,
    selected: Option<&str>,
    evidence: bool,
    out: &mut impl Write,
) -> Result<Vec<Issue>> {
    let mut values = millrace::default_inputs(m)?;
    let mut decoded = std::collections::BTreeMap::new();
    let mut seen = BTreeSet::new();
    for binding in args.unwrap_or_default() {
        let k = binding.name.as_str();
        if !seen.insert(k) {
            return Err(Issue::new(site, IssueKind::Duplicate, k).into());
        }
        let (id, ty) = m
            .ports
            .get(k)
            .ok_or_else(|| Issue::new(site, IssueKind::Unknown, k))?;
        if let Some(v) = crate::input::scalar(ty, &binding.value) {
            values.insert(*id, v);
        } else if let Some(v) = crate::input::value(ty, &binding.value) {
            decoded.insert(*id, v);
        } else {
            return Err(
                Issue::new(m.port_sites[id], IssueKind::Domain, binding.value.as_str()).into(),
            );
        }
    }
    let roots: Vec<_> = if let Some(name) = selected {
        vec![
            m.outputs
                .get(name)
                .ok_or_else(|| Issue::new(site, IssueKind::Unknown, name))?
                .0,
        ]
    } else {
        m.outputs.values().map(|v| v.0).collect()
    };
    let program = ModelProgram::compile(m, &roots, site)?;
    if args.is_none() {
        for (name, (_, ty)) in &m.ports {
            writeln!(out, "in {name}  {}", ty.label())?
        }
        for (name, (root, ty)) in &m.outputs {
            if roots.contains(root) {
                writeln!(out, "out {name}  {}", ty.label())?
            }
        }
        if let Some(plan) = program.scalar_plan() {
            for step in plan.steps() {
                writeln!(out, "{}  {:?}", step.source.0, step.operation)?
            }
        } else if let Some(plan) = program.procedure_plan() {
            for proc in &plan.routines {
                writeln!(out, "{}  {} instructions", proc.name, proc.steps.len())?;
            }
        }
        return Ok(vec![]);
    }
    let fixed = m
        .defaults
        .keys()
        .map(|k| {
            let i = m.ports[k].0;
            (i, values[&i])
        })
        .collect();
    let activation = program.prepare_with_fixed(&backend(), &fixed)?;
    decoded.extend(
        values
            .into_iter()
            .map(|(k, v)| (k, millrace::value_from_cell(v))),
    );
    let mut worker = activation.worker();
    let result = worker.evaluate_values(&decoded)?;
    for (key, (id, _)) in &m.outputs {
        if let Some(v) = result.get(id) {
            writeln!(out, "{key} = {v}")?
        }
    }
    solves(out, worker.solves(), evidence)
}
pub fn solves(
    out: &mut impl Write,
    solves: &[(SourceSpan, millrace_numerics::Solution)],
    evidence: bool,
) -> Result<Vec<Issue>> {
    if evidence {
        for (_, solution) in solves {
            writeln!(
                out,
                "{:?} v1  {} × {}  rank = {}",
                solution.method, solution.shape.0, solution.shape.1, solution.rank
            )?;
            for (i, squared) in solution.residual_squared.iter().enumerate() {
                writeln!(out, "residual_squared[{i}] = {squared}")?
            }
        }
    }
    Ok(millrace_frontend::warnings(solves).collect())
}
pub fn display(value: Cell) -> String {
    match value {
        Cell::Bool(v) => v.to_string(),
        Cell::Int(v) => v.to_string(),
        Cell::Ratio(q) if q.denominator() == 1 => q.numerator().to_string(),
        Cell::Ratio(q) => format!("{}/{}", q.numerator(), q.denominator()),
    }
}
