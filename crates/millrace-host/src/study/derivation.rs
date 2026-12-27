use millrace::{BoundModel, study::Derivation};
use millrace_frontend::Workspace;
use millrace_protocol::{
    host::PAGE,
    study::{annotated_step, step},
};
use serde_json::{Value, json};

pub fn page(d: &Derivation, m: &BoundModel, offset: usize, source: Option<&Workspace>, complete: bool) -> Value {
    let steps: Vec<_> = d
        .steps
        .iter()
        .skip(offset)
        .take(PAGE)
        .map(|s| {
            let Some(w) = source else {
                return step(s);
            };

            annotated_step(
                s,
                |id| Workspace::study_literal(m, id),
                |id| {
                    let site = w.expression_site(m, id)?;

                    Some(w.source(site.source().file)?.text()[site.range()].trim())
                },
            )
        })
        .collect();

    let inputs: std::collections::BTreeMap<_, _> = m.ports.iter().map(|(name, (id, _))| (name, id.0)).collect();

    json!({
        "variable": d.variable.0, "parameter": d.parameter.map(|id|id.0), "inputs": inputs,
        "count": d.steps.len(), "steps": steps, "complete": complete
    })
}
