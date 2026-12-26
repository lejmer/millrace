mod derivation;

use crate::{
    Reply, fail,
    model::{Revision, diagnostic, location},
};
use millrace::{
    BytecodeBackend, Cell,
    study::{self, Budget, Finding},
};
use millrace_protocol::host::PAGE;
use serde_json::{Value, json};

const VM: BytecodeBackend = BytecodeBackend { instruction_limit: 1_000_000 };

fn value(c: Cell) -> Value {
    match c {
        Cell::Int(n) => json!({"int":n}),
        Cell::Bool(b) => json!({"bool":b}),
        Cell::Ratio(r) => json!({"ratio":[r.numerator(),r.denominator()]}),
    }
}

pub struct ResultSet {
    pub revision: u32,
    pub name: String,
    pub steps: usize,
    bound: std::sync::Arc<millrace_frontend::BoundStudy>,
    report: study::Report,
}

impl Revision {
    pub fn evaluate(
        &self,
        revision: u32,
        name: String,
        steps: usize,
        token: &dyn millrace_base::Cancellation,
    ) -> Reply<ResultSet> {
        if steps > 1_000_000 {
            return Err(fail("limit"));
        }

        let w = &self.workspace;
        let error = |d| json!({"code":"study","diagnostics":[diagnostic(w,&d)]});

        let bound = w
            .study(&self.module, &name, token)
            .map_err(|_| fail("cancelled"))?
            .ok_or_else(|| fail("study"))?
            .map_err(error)?;

        let m = bound.model();
        let result = study::run_cancellable(m, &bound.study, &VM, Budget { steps, ..Default::default() }, token);

        if token.cancelled() {
            return Err(fail("cancelled"));
        }

        let report = result.map_err(error)?;

        Ok(ResultSet { revision, name, steps, bound, report })
    }

    pub fn study_page(&self, results: &ResultSet, offset: usize) -> Value {
        let w = &self.workspace;
        let ResultSet { name, bound, report, .. } = results;
        let m = bound.model();

        let trial = |t: &study::Trial| {
            let inputs: std::collections::BTreeMap<_, _> = m
                .ports
                .iter()
                .filter_map(|(name, (id, _))| Some((name, value(*t.inputs.get(id)?))))
                .collect();

            let outputs: std::collections::BTreeMap<_, _> = m
                .outputs
                .iter()
                .filter_map(|(name, (id, _))| Some((name, value(*t.outputs.get(id)?))))
                .collect();

            json!({"inputs":inputs,"outputs":outputs})
        };

        let cases: Vec<_> = report
            .cases
            .iter()
            .skip(offset)
            .take(PAGE)
            .map(|c| json!({"baseline":trial(&c.baseline),"treatment":c.treatment.as_ref().map(trial)}))
            .collect();

        let mut evidence = Value::Null;

        let finding = match &report.finding {
            Finding::Empty => "empty",
            Finding::Records => "records",
            Finding::Entailed => "entailed",
            Finding::Refuted => "refuted",
            Finding::Open => "open",
            Finding::Derived(d) => {
                let steps: Vec<_> = d.steps.iter().skip(offset).take(PAGE).map(derivation::step).collect();

                let inputs: std::collections::BTreeMap<_, _> =
                    m.ports.iter().map(|(name, (id, _))| (name, id.0)).collect();

                evidence = json!({
                    "variable": d.variable.0, "parameter": d.parameter.map(|id|id.0), "inputs": inputs,
                    "count": d.steps.len(), "steps": steps, "complete": d.complete()
                });

                "derived"
            }
            Finding::Supports(proofs) | Finding::PartialSupports(proofs, _) => {
                let page: Vec<_> = proofs
                    .iter()
                    .skip(offset)
                    .take(PAGE)
                    .map(|p| json!({"consistency":p.consistency,"removals":p.removals}))
                    .collect();

                let candidates: Vec<_> = bound.study.candidates.iter().map(|c| &c.name).collect();

                evidence = json!({"count": proofs.len(), "proofs": page, "candidates": candidates});

                if matches!(report.finding, Finding::Supports(_)) {
                    "supports"
                } else {
                    "partial"
                }
            }
            Finding::Frontier(_) => "partial",
        };

        let diagnostics: Vec<_> = report.diagnostics.iter().map(|d| diagnostic(w, d)).collect();

        let mut result = json!({
            "name": name, "offset": offset, "site": location(w,bound.study.site), "finding": finding,
            "case_count": report.cases.len(), "excluded": report.excluded, "diagnostics": diagnostics
        });

        result["evidence"] = evidence;
        result["cases"] = Value::Array(cases);

        result
    }

    pub fn generate(&self, name: &str) -> Reply {
        let g = self
            .workspace
            .emit_study(&self.module, name)
            .map_err(|d| diagnostic(&self.workspace, &d))?;

        let origins: Vec<_> = g
            .origins
            .iter()
            .map(|o| json!({"bytes":[o.bytes.start,o.bytes.end],"origin":location(&self.workspace,o.source)}))
            .collect();

        Ok(json!({"text":g.text,"origins":origins}))
    }

    pub fn research(&self, job: Value) -> Reply {
        let job = serde_json::from_value(job).map_err(|_| fail("manifest"))?;

        let report = self
            .workspace
            .research(&self.module, job, &VM, self.site)
            .map_err(|d| diagnostic(&self.workspace, &d))?;

        serde_json::to_value(report).map_err(|_| fail("encode"))
    }
}

/// Compare scientific results independently of file names and source positions.
/// Keep each typed report once. Only materialise the current pair of pages.
pub fn compare(
    left: &Revision,
    a: &ResultSet,
    right: &Revision,
    b: &ResultSet,
    token: &dyn millrace_base::Cancellation,
) -> Reply {
    let mut offset = 0;
    let mut first = Value::Null;
    let mut equal_evidence = true;

    loop {
        if token.cancelled() {
            return Err(fail("cancelled"));
        }

        let x = left.study_page(a, offset);
        let y = right.study_page(b, offset);

        equal_evidence &= x["evidence"] == y["evidence"];

        let cases = x["cases"].as_array().unwrap();
        let other = y["cases"].as_array().unwrap();

        if first.is_null()
            && let Some(i) = (0..cases.len().max(other.len())).find(|&i| cases.get(i) != other.get(i))
        {
            first = json!({"index":offset+i,"left":cases.get(i),"right":other.get(i)});
        }

        let last = |v: &Value| {
            v["case_count"]
                .as_u64()
                .unwrap()
                .max(v["evidence"]["count"].as_u64().unwrap_or(0))
        };

        offset += PAGE;

        if offset as u64 >= last(&x).max(last(&y)) {
            return Ok(json!({
                "left": x["finding"], "right": y["finding"], "first": first,
                "left_diagnostics": x["diagnostics"], "right_diagnostics": y["diagnostics"],
                "same_evidence": equal_evidence, "same_exclusions": x["excluded"]==y["excluded"]
            }));
        }
    }
}
