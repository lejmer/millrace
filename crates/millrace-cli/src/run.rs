use millrace_binder::{BoundModel, parse_number};
use millrace_core::{InputId, RootId};
use millrace_execution_ir::ExecutionPlan;
use millrace_numerics::Rational;
use millrace_runtime::{Activation, Cell};
use millrace_symbols::{Domain, ScalarValue, Type};
use millrace_vm::BytecodeBackend;
use std::collections::{BTreeMap as Map, BTreeSet};

pub fn plan(m: &BoundModel, output: Option<&str>) -> Result<ExecutionPlan, String> {
    let roots: Vec<_> = m
        .outputs
        .iter()
        .filter(|(k, _)| output.is_none_or(|o| o == k.as_str()))
        .map(|(_, x)| x.0)
        .collect();
    if roots.is_empty() {
        return Err("No matching output".into());
    }
    millrace_compilation::compile_outputs(&m.ir, &roots).map_err(|e| format!("{e:?}"))
}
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
pub fn execute(
    plan: &ExecutionPlan,
    inputs: &Map<InputId, Cell>,
) -> Result<Map<RootId, Cell>, String> {
    let backend = BytecodeBackend {
        instruction_limit: 1_000_000,
    };
    Activation::prepare(plan, &backend)
        .and_then(|p| p.evaluate(inputs))
        .map_err(|e| format!("{e:?}"))
}
pub fn evaluate(
    m: &BoundModel,
    plan: &ExecutionPlan,
    inputs: &Map<InputId, Cell>,
) -> Result<Map<RootId, Cell>, String> {
    let mut result = Map::new();
    for post in [false, true] {
        for c in m.contracts.iter().filter(|c| {
            c.post == post
                && c.port.is_none_or(|id| {
                    plan.inputs().iter().any(|i| i.id == id) || inputs.contains_key(&id)
                })
                && c.output
                    .is_none_or(|r| plan.outputs().iter().any(|o| o.root == r))
        }) {
            let guard = millrace_compilation::compile_output(&m.ir, c.test)
                .map_err(|e| format!("{e:?}"))?;
            if c.fixed
                && guard
                    .inputs()
                    .iter()
                    .any(|i| matches!(i.binding.source, millrace_symbols::BindingSource::Column(_)))
            {
                return Err(format!("MR-C004 {:?}", c.span));
            }
            if execute(&guard, inputs)?[&c.test] != Cell::Bool(true) {
                return Err(format!("MR-R004 {:?}", c.span));
            }
        }
        if !post {
            result = execute(plan, inputs)?
        }
    }
    Ok(result)
}
pub fn model(m: &BoundModel, args: &[String], inspect: bool) -> Result<(), String> {
    let mut selected = None;
    let mut values = Map::new();
    let mut seen = BTreeSet::new();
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
    for arg in args {
        let (k, v) = arg.split_once('=').ok_or("Expected NAME=VALUE")?;
        if !seen.insert(k) {
            return Err(format!("Duplicate binding {k}"));
        }
        if k == "--out" {
            selected = Some(v);
            continue;
        }
        let (id, ty) = m.ports.get(k).ok_or_else(|| format!("Unknown port {k}"))?;
        values.insert(
            *id,
            parse(ty, v).ok_or_else(|| format!("Invalid value {arg}"))?,
        );
    }
    let p = plan(m, selected)?;
    if inspect {
        println!("{:#?}\n{:#?}\n{p:#?}", m.ports, m.outputs);
        return Ok(());
    }
    let result = evaluate(m, &p, &values)?;
    for (key, (id, _)) in &m.outputs {
        if let Some(v) = result.get(id) {
            println!("{key} = {}", display(*v))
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
