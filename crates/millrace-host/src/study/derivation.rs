use millrace::{BoundModel, study::Derivation};
use millrace_protocol::{host::PAGE, study::step};
use serde_json::{Value, json};

pub fn page(d: &Derivation, m: &BoundModel, offset: usize) -> Value {
    let steps: Vec<_> = d.steps.iter().skip(offset).take(PAGE).map(step).collect();

    let inputs: std::collections::BTreeMap<_, _> = m.ports.iter().map(|(name, (id, _))| (name, id.0)).collect();

    json!({
        "variable": d.variable.0, "parameter": d.parameter.map(|id|id.0), "inputs": inputs,
        "count": d.steps.len(), "steps": steps, "complete": d.complete()
    })
}
