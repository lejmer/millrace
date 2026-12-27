mod derivation;

use crate::{
    Reply, fail,
    model::{Revision, diagnostic, location},
};
use millrace::{
    BytecodeBackend,
    study::{self, Budget, Finding},
};
use millrace_protocol::{host::PAGE, study::value};
use serde_json::{Value, json};

const VM: BytecodeBackend = BytecodeBackend { instruction_limit: 1_000_000 };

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

    pub fn study_page(&self, results: &ResultSet, offset: usize, locale: Option<millrace_messages::Locale>) -> Value {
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
                evidence = derivation::page(d, m, offset);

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

        let diagnostics = locale.map(|l| localized(self, results, l));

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

fn localized(r: &Revision, set: &ResultSet, locale: millrace_messages::Locale) -> Vec<Value> {
    set.report
        .diagnostics
        .iter()
        .map(|d| crate::model::localized_diagnostic(&r.workspace, d, locale))
        .collect()
}

/// Compare scientific results independently of file names and source positions.
/// Keep each typed report once. Only materialise the current pair of pages.
pub fn compare(
    left: &Revision,
    a: &ResultSet,
    right: &Revision,
    b: &ResultSet,
    token: &dyn millrace_base::Cancellation,
    locale: millrace_messages::Locale,
) -> Reply {
    let mut offset = 0;
    let mut first = Value::Null;
    let mut equal_evidence = true;
    let mut changed = 0usize;

    loop {
        if token.cancelled() {
            return Err(fail("cancelled"));
        }

        let x = left.study_page(a, offset, None);
        let y = right.study_page(b, offset, None);

        equal_evidence &= x["evidence"] == y["evidence"];

        let cases = x["cases"].as_array().unwrap();
        let other = y["cases"].as_array().unwrap();

        for i in 0..cases.len().max(other.len()) {
            if cases.get(i) != other.get(i) {
                changed += 1;

                if first.is_null() {
                    first = json!({"index":offset+i,"left":cases.get(i),"right":other.get(i)});
                }
            }
        }

        let last = |v: &Value| {
            v["case_count"]
                .as_u64()
                .unwrap()
                .max(v["evidence"]["count"].as_u64().unwrap_or(0))
        };

        offset += PAGE;

        if offset as u64 >= last(&x).max(last(&y)) {
            use millrace::comparison::Verdict;

            let before = context(left, a);
            let after = context(right, b);
            let incomplete = |v: &Value| matches!(v["finding"].as_str(), Some("empty" | "partial" | "open"));

            let verdict = if a.bound.study.form != b.bound.study.form
                || before["signature"] != after["signature"]
                || before["target"] != after["target"]
            {
                Verdict::Incomparable
            } else if incomplete(&x) || incomplete(&y) {
                Verdict::Inconclusive
            } else if changed > 0
                || before != after
                || !equal_evidence
                || x["finding"] != y["finding"]
                || x["excluded"] != y["excluded"]
            {
                Verdict::Different
            } else {
                Verdict::Identical
            };

            return Ok(json!({
                "verdict":verdict,"changed":changed,"left_cases":x["case_count"],"right_cases":y["case_count"],
                "left_excluded":x["excluded"],"right_excluded":y["excluded"],
                "left_context":before,"right_context":after,
                "left": x["finding"], "right": y["finding"], "first": first,
                "left_diagnostics": localized(left,a,locale), "right_diagnostics": localized(right,b,locale),
                "has_evidence":!x["evidence"].is_null()||!y["evidence"].is_null(),
                "same_evidence": equal_evidence, "same_exclusions": x["excluded"]==y["excluded"]
            }));
        }
    }
}

fn context(rev: &Revision, set: &ResultSet) -> Value {
    use millrace::study::Request;
    use millrace_protocol::schema::ty;

    let m = set.bound.model();
    let s = &set.bound.study;

    let text = |span: millrace_source::SourceSpan| {
        rev.workspace.source(span.source().file).map(|file| &file.text()[span.range()])
    };

    let premises: Value = m
        .premises
        .iter()
        .map(|(name, p)| {
            (
                name.clone(),
                json!({"revision":p.revision,"source":text(p.definition),"origin":p.origin}),
            )
        })
        .collect();

    let inputs: Value = m.ports.iter().map(|(name, (_, t))| (name.clone(), ty(t))).collect();
    let outputs: Value = m.outputs.iter().map(|(name, (_, t))| (name.clone(), ty(t))).collect();

    let request = match s.request {
        Request::Record => json!("record"),
        Request::Supports => json!("supports"),
        Request::Counterexample => json!("counterexample"),
        Request::Prove => json!("prove"),
        Request::Derive(id) => json!({"derive":m.ports.iter().find(|(_, (k,_))|*k==id).map(|(n,_)|n)}),
    };

    let conditions: Vec<_> = s
        .filters
        .iter()
        .chain(&s.guards)
        .chain(s.requirements.iter().map(|r| &r.predicate))
        .map(|t| text(t.site))
        .collect();

    json!({"premises":premises,"conditions":conditions,"target":s.target.as_ref().and_then(|t|text(t.site)),
          "signature":{"inputs":inputs,"outputs":outputs,"request":request}})
}
