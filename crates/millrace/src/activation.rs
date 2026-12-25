//! Selection and preparation for repeated, atomic, single-instance activations.
use crate::{
    Backend, BoundModel, Cell, EvalError, ExecutionPlan, InputId, RootId, SourceSpan,
    compile_output, compile_outputs,
};
use millrace_diagnostics::{Diagnostic, DiagnosticCode as Code, Issue, IssueKind as Kind};
use millrace_model_ir::Condition;
use millrace_runtime::{Activation, SingleError};
use millrace_symbols::BindingSource;
use std::collections::BTreeMap;

pub struct ScalarProgram<'model> {
    model: &'model BoundModel,
    site: SourceSpan,
    outputs: ExecutionPlan,
    tests: Vec<(&'model Condition, ExecutionPlan)>,
}
pub struct ScalarActivation<'a> {
    model: &'a BoundModel,
    site: SourceSpan,
    outputs: Activation<'a>,
    tests: Vec<(&'a Condition, Activation<'a>)>,
    proven: BTreeMap<InputId, Cell>,
}
impl<'model> ScalarProgram<'model> {
    pub fn compile(
        model: &'model BoundModel,
        roots: &[RootId],
        site: SourceSpan,
    ) -> Result<Self, Issue> {
        let outputs = compile_outputs(&model.ir, roots)
            .map_err(|e| Issue::new(site, Kind::Existing(e.code()), e.to_string()))?;
        let mut tests = Vec::new();
        for c in &model.contracts {
            if c.output.is_some_and(|id| !roots.contains(&id)) {
                continue;
            }
            let plan = compile_output(&model.ir, c.test)
                .map_err(|e| Issue::new(c.span, Kind::Existing(e.code()), e.to_string()))?;
            tests.push((c, plan));
        }
        Ok(Self {
            model,
            site,
            outputs,
            tests,
        })
    }
    pub fn plan(&self) -> &ExecutionPlan {
        &self.outputs
    }
    /// Prove obligations against a run configuration. Retain the actual values
    /// used by proofs so a caller cannot silently reuse them after an edit.
    pub fn prepare_with_fixed(
        &self,
        backend: &dyn Backend,
        fixed: &BTreeMap<InputId, Cell>,
    ) -> Result<ScalarActivation<'_>, Issue> {
        let mut proven = BTreeMap::new();
        let outputs = Activation::prepare(&self.outputs, backend)
            .map_err(|e| failure(self.model, self.site, e))?;
        let mut tests = vec![];
        for (c, plan) in &self.tests {
            let test =
                Activation::prepare(plan, backend).map_err(|e| failure(self.model, c.span, e))?;
            let dynamic = plan.inputs().iter().any(|i| {
                matches!(i.binding.source, BindingSource::Column(_)) && !fixed.contains_key(&i.id)
            });
            if !dynamic {
                for i in plan.inputs() {
                    if matches!(i.binding.source, BindingSource::Column(_)) {
                        proven.insert(i.id, fixed[&i.id]);
                    }
                }
                let verdict = test.evaluate(fixed).map_err(|_| {
                    Issue::new(c.span, Kind::Existing(Code::UndefinedRequirement), "")
                })?;
                if verdict.get(&c.test) != Some(&Cell::Bool(true)) {
                    return Err(Issue::new(
                        c.span,
                        Kind::Existing(Code::RequirementViolated),
                        "",
                    ));
                }
                continue;
            }
            if c.fixed {
                return Err(Issue::new(
                    c.span,
                    Kind::Existing(Code::UnprovenRequirement),
                    "",
                ));
            }
            tests.push((*c, test))
        }
        Ok(ScalarActivation {
            model: self.model,
            site: self.site,
            outputs,
            tests,
            proven,
        })
    }
}
impl ScalarActivation<'_> {
    pub fn worker(&self) -> ScalarWorker<'_> {
        ScalarWorker {
            model: self.model,
            site: self.site,
            proven: &self.proven,
            outputs: self.outputs.worker(),
            tests: self.tests.iter().map(|(c, p)| (*c, p.worker())).collect(),
        }
    }
}
pub struct ScalarWorker<'a> {
    model: &'a BoundModel,
    site: SourceSpan,
    proven: &'a BTreeMap<InputId, Cell>,
    outputs: millrace_runtime::SingleWorker<'a>,
    tests: Vec<(&'a Condition, millrace_runtime::SingleWorker<'a>)>,
}
impl ScalarWorker<'_> {
    pub fn evaluate(
        &mut self,
        inputs: &BTreeMap<InputId, Cell>,
    ) -> Result<BTreeMap<RootId, Cell>, Issue> {
        for (port, value) in self.proven {
            if inputs.get(port) != Some(value) {
                return Err(Issue::new(
                    self.model.port_sites[port],
                    Kind::Existing(Code::UnprovenRequirement),
                    "",
                ));
            }
        }
        self.enforce(inputs, false)?;
        let values = self
            .outputs
            .evaluate(inputs)
            .map_err(|e| failure(self.model, self.site, e))?;
        self.enforce(inputs, true)?;
        Ok(values)
    }
    fn enforce(&mut self, inputs: &BTreeMap<InputId, Cell>, post: bool) -> Result<(), Issue> {
        for (c, test) in &mut self.tests {
            if c.post != post || c.port.is_some_and(|i| !inputs.contains_key(&i)) {
                continue;
            }
            let result = test
                .condition(inputs, c.test)
                .map_err(|e| failure(self.model, c.span, e))?;
            if !result {
                return Err(Issue::new(
                    c.span,
                    Kind::Existing(Code::RuntimeRequirementViolated),
                    "",
                ));
            }
        }
        Ok(())
    }
}
fn failure(model: &BoundModel, site: SourceSpan, error: SingleError) -> Issue {
    match error {
        SingleError::Missing(id) | SingleError::Invalid(id) => {
            let name = model
                .ports
                .iter()
                .find(|(_, v)| v.0 == id)
                .map_or("", |(n, _)| n);
            let kind = if matches!(error, SingleError::Missing(_)) {
                Kind::Missing
            } else {
                Kind::Existing(Code::InvalidInput)
            };
            Issue::new(
                model.port_sites.get(&id).copied().unwrap_or(site),
                kind,
                name,
            )
        }
        SingleError::Prepare(_) => Issue::new(site, Kind::ResourceLimit, ""),
        SingleError::Execute(e) => {
            let span = match e {
                EvalError::Arithmetic { expression, .. } => model.origins.get(&expression).copied(),
                _ => None,
            };
            Issue::new(span.unwrap_or(site), Kind::Existing(e.code()), "")
        }
    }
}

pub fn default_inputs(m: &BoundModel) -> Result<BTreeMap<InputId, Cell>, Issue> {
    m.defaults
        .iter()
        .map(|(key, &v)| {
            let id = m.ports[key].0;
            Ok((id, millrace_experiments::cases::cell(v, m.port_sites[&id])?))
        })
        .collect()
}
impl ScalarWorker<'_> {
    pub(super) fn values(
        &mut self,
        inputs: &BTreeMap<InputId, crate::Data>,
    ) -> Result<BTreeMap<RootId, crate::Data>, Issue> {
        let cells = inputs
            .iter()
            .map(|(&id, v)| Ok((id, crate::selection::cell(v, self.site)?)))
            .collect::<Result<_, Issue>>()?;
        Ok(self
            .evaluate(&cells)?
            .into_iter()
            .map(|(k, v)| (k, crate::selection::data(v)))
            .collect())
    }
}
