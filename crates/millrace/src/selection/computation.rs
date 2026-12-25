use super::{
    BTreeMap, Cell, Data, InputId, Issue, IssueKind as E, ProcedurePlan, RootId, SourceSpan, cell,
    data,
};
use crate::{Limits, Machine, ProcedureCause as Cause, ProcedureFailure, compile_routines};
use millrace_diagnostics::DiagnosticCode as Code;
use millrace_execution_ir::procedure::Step;
use millrace_expression_ir::routine::Operation;
use millrace_model_ir::Computation as Graph;
use millrace_vm::procedure::Image;

pub(super) struct Computation<'a> {
    pub plan: ProcedurePlan,
    graph: &'a Graph,
    roots: Vec<(RootId, usize)>,
    site: SourceSpan,
}
pub(super) struct Prepared<'a> {
    program: &'a Computation<'a>,
    image: Image<'a>,
    fixed: BTreeMap<InputId, Cell>,
}
pub(super) struct Worker<'a> {
    prepared: &'a Prepared<'a>,
    pub(super) machine: Machine<'a>,
    ports: Vec<Option<Data>>,
    entries: Vec<usize>,
    values: Vec<Data>,
}
fn failure(f: ProcedureFailure, site: SourceSpan, fixed: bool) -> Issue {
    let kind = match f.cause {
        Cause::Static => E::Existing(Code::RequirementViolated),
        Cause::Contract if fixed => E::Existing(Code::RequirementViolated),
        Cause::Contract => E::Existing(Code::RuntimeRequirementViolated),
        Cause::MissingPort(_) if fixed => E::Existing(Code::UnprovenRequirement),
        Cause::MissingPort(_) => E::Missing,
        Cause::Limit => E::ResourceLimit,
        Cause::ConstantCycle => E::Cycle,
        Cause::Invalid => E::InvalidCall,
        Cause::Numeric(_) if fixed => E::Existing(Code::UndefinedRequirement),
        Cause::Numeric(_) => E::Existing(Code::ArithmeticFailure),
    };
    Issue::new(f.site.unwrap_or(site), kind, "")
}
impl<'a> Computation<'a> {
    pub fn compile(graph: &'a Graph, roots: &[RootId], site: SourceSpan) -> Result<Self, Issue> {
        let invalid = || Issue::new(site, E::TypeMismatch, "");
        let plan = compile_routines(&graph.routines).map_err(|e| e.diagnostic(site))?;
        if graph.ports.len() != plan.ports.len() || graph.boundaries.len() != plan.ports.len() {
            return Err(invalid());
        }
        let roots = roots
            .iter()
            .map(|r| graph.entries.get(r).map(|id| (*r, *id)).ok_or_else(invalid))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            plan,
            graph,
            roots,
            site,
        })
    }
    fn targets(&self, ports: &[Option<Data>], entries: &mut Vec<usize>) {
        entries.clear();
        entries.extend(
            self.graph
                .boundaries
                .iter()
                .zip(ports)
                .filter_map(|(&id, v)| v.is_some().then_some(id)),
        );
        entries.push(self.graph.before);
        entries.extend(self.roots.iter().map(|x| x.1));
        entries.push(self.graph.after);
    }
    fn has_static(&self, roots: &[usize]) -> bool {
        let mut pending = roots.to_vec();
        let mut visited = vec![false; self.plan.routines.len()];
        while let Some(id) = pending.pop() {
            let Some(seen) = visited.get_mut(id) else {
                return true;
            };
            if std::mem::replace(seen, true) {
                continue;
            }
            for (_, step) in &self.plan.routines[id].steps {
                match step {
                    Step::Assert(_, true) => return true,
                    Step::Set(
                        _,
                        Operation::Constant(i) | Operation::Literal(Data::Callable(i)),
                    ) => pending.push(*i),
                    _ => {}
                }
            }
        }
        false
    }
    pub fn prepare(&self, fixed: &BTreeMap<InputId, Cell>) -> Result<Prepared<'_>, Issue> {
        let image = Image::prepare(&self.plan, Limits::default())
            .ok_or_else(|| Issue::new(self.site, E::ResourceLimit, ""))?
            .precompute(&self.graph.constants)
            .map_err(|f| failure(f, self.site, true))?;
        let ports: Vec<_> = self
            .graph
            .ports
            .iter()
            .map(|i| fixed.get(i).copied().map(data))
            .collect();
        let mut entries = vec![];
        self.targets(&ports, &mut entries);
        let mandatory = self.has_static(&entries);
        if mandatory || ports.iter().all(Option::is_some) {
            image
                .worker()
                .activate(&entries, &ports)
                .map_err(|f| failure(f, self.site, true))?;
        }
        Ok(Prepared {
            program: self,
            image,
            fixed: fixed.clone(),
        })
    }
}
impl Prepared<'_> {
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            prepared: self,
            machine: self.image.worker(),
            values: vec![],
            ports: vec![None; self.program.graph.ports.len()],
            entries: vec![],
        }
    }
}
impl Worker<'_> {
    fn run(
        &mut self,
        mut read: impl FnMut(InputId) -> Option<Data>,
    ) -> Result<impl Iterator<Item = (RootId, Data)> + '_, Issue> {
        self.machine.evidence.clear();
        let p = self.prepared.program;
        for (port, &id) in self.ports.iter_mut().zip(&p.graph.ports) {
            *port = read(id).or_else(|| p.graph.defaults.get(&id).cloned());
            if let Some(&v) = self.prepared.fixed.get(&id)
                && port.as_ref().and_then(|v| cell(v, p.site).ok()) != Some(v)
            {
                return Err(Issue::new(
                    p.site,
                    E::Existing(Code::UnprovenRequirement),
                    "",
                ));
            }
        }
        p.targets(&self.ports, &mut self.entries);
        self.machine
            .activate_into(&self.entries, &self.ports, &mut self.values)
            .map_err(|f| failure(f, p.site, false))?;
        let start = self.values.len() - 1 - p.roots.len();
        Ok(p.roots.iter().map(|x| x.0).zip(self.values.drain(start..)))
    }
    pub fn values(
        &mut self,
        inputs: &BTreeMap<InputId, Data>,
    ) -> Result<BTreeMap<RootId, Data>, Issue> {
        Ok(self.run(|id| inputs.get(&id).cloned())?.collect())
    }
    pub fn evaluate(
        &mut self,
        inputs: &BTreeMap<InputId, Cell>,
    ) -> Result<BTreeMap<RootId, Cell>, Issue> {
        let site = self.prepared.program.site;
        self.run(|id| inputs.get(&id).copied().map(data))?
            .map(|(id, v)| Ok((id, cell(&v, site)?)))
            .collect()
    }
}
