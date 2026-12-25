use crate::{
    command::Binding,
    driver::{Result, backend},
};
use millrace::{BoundModel, Cell, ModelProgram};
use millrace_binder::parse_number;
use millrace_diagnostics::{Issue, IssueKind};
use millrace_numerics::Rational;
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, ScalarValue, Type};
use std::collections::{BTreeMap as Map, BTreeSet};
use std::io::Write;

pub fn parse(ty: &Type, s: &str) -> Option<Cell> {
    let q = || {
        if let Some((a, b)) = s.split_once('/') {
            Rational::new(a.parse().ok()?, b.parse().ok()?).ok()
        } else {
            parse_number(s, 0)
        }
    };
    match ty {
        Type::Bool => Some(Cell::Bool(s.parse().ok()?)),
        Type::Number(Domain::Int, _) => Some(Cell::Int(s.parse().ok()?)),
        Type::Number(Domain::Rational, _) => Some(Cell::Ratio(q()?)),
        _ => None,
    }
}

pub fn defaults(m: &BoundModel) -> Map<millrace::InputId, Cell> {
    let mut values = Map::new();

    for (key, v) in &m.defaults {
        values.insert(
            m.ports[key].0,
            match *v {
                ScalarValue::Boolean(v) => Cell::Bool(v),
                ScalarValue::Integer(i) => Cell::Int(i),
                ScalarValue::Ratio {
                    numerator,
                    denominator,
                } => Cell::Ratio(Rational::new(numerator, denominator).unwrap()),
            },
        );
    }

    values
}
pub fn model(
    m: &BoundModel,
    site: SourceSpan,
    args: Option<&[Binding]>,
    selected: Option<&str>,
    out: &mut impl Write,
) -> Result<()> {
    let mut values = defaults(m);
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
        let cell = parse(ty, &binding.value).ok_or_else(|| {
            Issue::new(m.port_sites[id], IssueKind::Domain, binding.value.as_str())
        })?;
        values.insert(*id, cell);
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
        for step in program.plan().steps() {
            writeln!(out, "{}  {:?}", step.source.0, step.operation)?
        }
        return Ok(());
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
    let result = activation.evaluate(&values)?;
    for (key, (id, _)) in &m.outputs {
        if let Some(v) = result.get(id) {
            writeln!(out, "{key} = {}", display(*v))?
        }
    }
    Ok(())
}
pub fn display(value: Cell) -> String {
    match value {
        Cell::Bool(v) => v.to_string(),
        Cell::Int(v) => v.to_string(),
        Cell::Ratio(q) if q.denominator() == 1 => q.numerator().to_string(),
        Cell::Ratio(q) => format!("{}/{}", q.numerator(), q.denominator()),
    }
}
