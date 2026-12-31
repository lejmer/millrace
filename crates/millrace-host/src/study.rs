mod compare;
mod derivation;

pub(crate) use compare::compare;

use crate::{
    Reply, fail,
    model::{Revision, diagnostic, location},
};
use millrace::{
    BytecodeBackend,
    study::{self, Budget, Finding},
};
use millrace_protocol::{
    host::PAGE,
    study::{Outcome, value},
};
use serde_json::{Value, json};

const VM: BytecodeBackend = BytecodeBackend { instruction_limit: 1_000_000 };

pub struct ResultSet {
    pub revision: u32,
    pub name: String,
    pub steps: usize,
    captures: Option<Value>,
    bound: std::sync::Arc<millrace_frontend::BoundStudy>,
    // Checking a derivation visits every step. Do it once across all pages.
    outcome: Outcome,
    report: study::Report,
}

impl Revision {
    pub fn evaluate(
        &self,
        revision: u32,
        name: String,
        steps: usize,
        token: &dyn millrace_base::Cancellation,
        retention: &mut study::Retention,
        inputs: Option<Vec<(String, String)>>,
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

        let (program, captures) = match inputs {
            Some(parts) => crate::empirical::attached(&bound.study, parts, token).map_err(error)?,
            None => (std::borrow::Cow::Borrowed(&bound.study), None),
        };

        let result = study::run_metered(m, &program, &VM, Budget { steps, ..Default::default() }, token, retention);

        drop(program);

        if retention.refused() {
            return Err(fail("memory"));
        }

        if token.cancelled() {
            return Err(fail("cancelled"));
        }

        let report = result.map_err(error)?;

        let outcome = report.finding.outcome();

        // The fixed study allowance includes one ordinary reply. Very wide
        // interfaces can exceed it even with a bounded number of rows.
        let rows = report.cases.len().min(PAGE);

        let width = m
            .ports
            .keys()
            .chain(m.outputs.keys())
            .fold(0usize, |bytes, key| bytes.saturating_add(384 + key.len().saturating_mul(2)));

        let page = width.saturating_mul(rows).saturating_mul(2);

        if page.saturating_sub(crate::budget::STUDY) > retention.remaining() {
            return Err(fail("memory"));
        }

        Ok(ResultSet {
            revision,
            name,
            steps,
            bound,
            captures,
            outcome,
            report,
        })
    }

    pub fn study_page(&self, results: &ResultSet, offset: usize, locale: millrace_messages::Locale) -> Value {
        let w = &self.workspace;
        let ResultSet { name, bound, report, .. } = results;
        let m = bound.model();

        let cases: Vec<_> = (offset..report.cases.len())
            .take(PAGE)
            .filter_map(|i| results.case(i))
            .collect();

        let evidence = match &report.finding {
            Finding::Derived(d) => derivation::page(d, m, offset, w, results.outcome == Outcome::Derived),
            Finding::Supports(proofs) | Finding::PartialSupports(proofs, _) => {
                let page: Vec<_> = proofs
                    .iter()
                    .skip(offset)
                    .take(PAGE)
                    .map(|p| json!({"consistency":p.consistency,"removals":p.removals}))
                    .collect();

                let candidates: Vec<_> = bound.study.candidates.iter().map(|c| &c.name).collect();

                json!({"count": proofs.len(), "proofs": page, "candidates": candidates})
            }
            _ => Value::Null,
        };

        let diagnostics = localized(self, results, locale);

        let mut result = json!({
            "name": name, "revision": results.revision, "steps": results.steps, "offset": offset,
            "site": location(w, bound.study.site), "finding": results.outcome,
            "eligible":report.eligible, "domain_complete":report.domain_complete,
            "case_count": report.cases.len(), "excluded": report.excluded, "diagnostics": diagnostics
        });

        if offset == 0 {
            result["context"] = context(self, results);

            if let Some(inputs) = &results.captures {
                result["context"]["observations"] = inputs.clone();
            }
        }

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

// One projection for comparison and delivery. A sparse trial may omit
// declared cells. Local slot numbers have no meaning in another revision.
fn inputs<'a>(
    model: &'a millrace::BoundModel,
    trial: &'a study::Trial,
) -> impl Iterator<Item = (&'a String, &'a millrace::Cell)> {
    model
        .ports
        .iter()
        .filter_map(|(name, (id, _))| Some((name, trial.inputs.get(id)?)))
}

fn outputs<'a>(
    model: &'a millrace::BoundModel,
    trial: &'a study::Trial,
) -> impl Iterator<Item = (&'a String, &'a millrace::Cell)> {
    model
        .outputs
        .iter()
        .filter_map(|(name, (id, _))| Some((name, trial.outputs.get(id)?)))
}

impl ResultSet {
    fn case(&self, index: usize) -> Option<Value> {
        let c = self.report.cases.get(index)?;
        let m = self.bound.model();

        let trial = |t: &study::Trial| {
            let inputs: Value = inputs(m, t).map(|(name, cell)| (name.clone(), value(*cell))).collect();
            let outputs: Value = outputs(m, t).map(|(name, cell)| (name.clone(), value(*cell))).collect();

            json!({"inputs":inputs,"outputs":outputs})
        };

        Some(json!({"baseline":trial(&c.baseline),"treatment":c.treatment.as_ref().map(trial)}))
    }
}

fn context(rev: &Revision, set: &ResultSet) -> Value {
    use millrace::study::Request;
    use millrace_protocol::schema::ty;

    let m = set.bound.model();
    let s = &set.bound.study;

    let text = |span: millrace_source::SourceSpan| rev.workspace.source_text(span);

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
        .chain(s.information.iter().map(|i| text(i.site)))
        .collect();

    json!({"premises":premises,"conditions":conditions,"target":s.target.as_ref().and_then(|t|text(t.site)),
          "signature":{"inputs":inputs,"outputs":outputs,"request":request}})
}
