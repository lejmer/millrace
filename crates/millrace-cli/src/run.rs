mod inspect;
mod report;
mod solve;
mod tables;
mod values;

use crate::presentation::{Monitor, Phase};
use crate::{
    command::Binding,
    driver::{Result, backend},
};
use millrace::{BoundModel, Cell, ModelProgram};
use millrace_diagnostics::{Issue, IssueKind};
use millrace_source::SourceSpan;
use millrace_syntax::SyntaxNode;
pub use report::Report;
use std::collections::BTreeSet;
use std::io::Write;

#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub name: &'a str,
    pub module: &'a str,
    pub site: SourceSpan,
    pub def: SyntaxNode<'a>,
}

pub struct Request<'a> {
    pub bindings: Option<&'a [Binding]>,
    pub selected: Option<&'a str>,
    pub evidence: bool,
}

pub fn model(
    m: &BoundModel,
    target: Target<'_>,
    request: Request<'_>,
    mut report: Report<'_>,
    progress: &mut Monitor,
    out: &mut impl Write,
) -> Result<Vec<Issue>> {
    let Request { bindings: args, selected, evidence } = request;
    let site = target.site;
    let mut values = millrace::default_inputs(m)?;
    let mut decoded = std::collections::BTreeMap::new();
    let mut seen = BTreeSet::new();

    for binding in args.unwrap_or_default() {
        let k = binding.name.as_str();

        if !seen.insert(k) {
            return Err(Issue::source(site, IssueKind::Duplicate, k).into());
        }

        let (id, ty) = m.ports.get(k).ok_or_else(|| Issue::source(site, IssueKind::Unknown, k))?;

        if let Some(v) = crate::input::scalar(ty, &binding.value) {
            values.insert(*id, v);
        } else if let Some(v) = crate::input::value(ty, &binding.value) {
            decoded.insert(*id, v);
        } else {
            return Err(Issue::source(m.port_sites[id], IssueKind::Domain, binding.value.as_str()).into());
        }
    }

    let roots: Vec<_> = if let Some(name) = selected {
        vec![
            m.outputs
                .get(name)
                .ok_or_else(|| Issue::source(site, IssueKind::Unknown, name))?
                .0,
        ]
    } else {
        m.outputs.values().map(|v| v.0).collect()
    };

    progress.phase(
        out,
        if args.is_some() {
            Phase::Preparing
        } else {
            Phase::Inspecting
        },
        target.name,
    )?;

    let program = ModelProgram::compile(m, &roots, site)?;

    if args.is_none() {
        decoded.extend(values.into_iter().map(|(k, v)| (k, millrace::value_from_cell(v))));
        report.begin(out, "inspect", millrace_messages::Label::Inspection, target)?;
        report.interface(out, target, m, &decoded, &seen, values::Mode::Inspect(selected))?;
        report.plan(out, m, &program)?;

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

    decoded.extend(values.into_iter().map(|(k, v)| (k, millrace::value_from_cell(v))));

    let mut worker = activation.worker();

    progress.phase(out, Phase::Running, target.name)?;

    let result = worker.evaluate_values(&decoded)?;

    report.begin(out, "run", millrace_messages::Label::Run, target)?;
    report.interface(out, target, m, &decoded, &seen, values::Mode::Run(&result))?;

    report.finish(out, worker.solves(), evidence, result.len())
}

pub fn display(value: Cell) -> String {
    match value {
        Cell::Bool(v) => v.to_string(),
        Cell::Int(v) => v.to_string(),
        Cell::Ratio(q) if q.denominator() == 1 => q.numerator().to_string(),
        Cell::Ratio(q) => format!("{}/{}", q.numerator(), q.denominator()),
    }
}
