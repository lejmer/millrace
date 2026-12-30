use super::{BTreeMap, Cell, Data, InputId, Issue, IssueKind as E, ProcedurePlan, RootId, SourceSpan, cell, data};
use crate::{Limits, Machine, ProcedureCause as Cause, ProcedureFailure, compile_routines};
use millrace_diagnostics::DiagnosticCode as Code;
use millrace_execution_ir::procedure::Step;
use millrace_expression_ir::routine::Operation;
use millrace_model_ir::Computation as Graph;
use millrace_vm::procedure::Image;

pub(super) struct Computation<'a> {
    pub plan: ProcedurePlan,
    draws: Vec<millrace_execution_ir::dynamics::DrawPort>,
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
    pub(super) realization: millrace_symbols::dynamics::Realisation,
    pub(super) occurrence: u64,
    ports: Vec<Option<Data>>,
    entries: Vec<usize>,
    values: Vec<Data>,
}

pub(crate) fn failure(f: ProcedureFailure, site: SourceSpan, fixed: bool) -> Issue {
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

    Issue::new(f.site.unwrap_or(site), kind)
}

impl<'a> Computation<'a> {
    pub fn compile(graph: &'a Graph, roots: &[RootId], site: SourceSpan) -> Result<Self, Issue> {
        let invalid = || Issue::new(site, E::TypeMismatch);
        let plan = compile_routines(&graph.routines).map_err(|e| e.diagnostic(site))?;

        let draws = millrace_compilation::procedure::model_draws(graph);

        if graph.ports.len() + draws.len() != plan.ports.len()
            || graph.boundaries.len() != graph.ports.len()
            || graph.ports.iter().any(|id| id.0 as usize >= plan.ports.len())
            || draws.iter().any(|d| d.port >= plan.ports.len())
        {
            return Err(invalid());
        }

        let roots = roots
            .iter()
            .map(|r| graph.entries.get(r).map(|id| (*r, *id)).ok_or_else(invalid))
            .collect::<Result<_, _>>()?;

        Ok(Self { plan, graph, roots, site, draws })
    }

    fn targets(&self, ports: &[Option<Data>], entries: &mut Vec<usize>) {
        entries.clear();

        entries.extend(
            self.graph
                .boundaries
                .iter()
                .zip(&self.graph.ports)
                .filter_map(|(&id, port)| ports[port.0 as usize].is_some().then_some(id)),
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
                    Step::Set(_, Operation::Constant(i) | Operation::Literal(Data::Callable(i))) => pending.push(*i),
                    _ => {}
                }
            }
        }

        false
    }

    pub fn prepare(&self, fixed: &BTreeMap<InputId, Cell>) -> Result<Prepared<'_>, Issue> {
        let image = Image::prepare(&self.plan, Limits::default())
            .ok_or_else(|| Issue::new(self.site, E::ResourceLimit))?
            .precompute(&self.graph.constants)
            .map_err(|f| failure(f, self.site, true))?;

        let mut ports = vec![None; self.plan.ports.len()];

        for &id in &self.graph.ports {
            ports[id.0 as usize] = fixed.get(&id).copied().map(data);
        }

        let mut entries = vec![];

        self.targets(&ports, &mut entries);

        let mandatory = self.has_static(&entries);

        if mandatory || self.graph.ports.iter().all(|id| ports[id.0 as usize].is_some()) {
            let mut worker = image.worker();

            if let Err(f) = worker.activate(&entries, &ports) {
                // A draw is never fabricated during preparation. Check
                // independent, closed roots even if a sibling needs a draw.
                if mandatory || !matches!(f.cause, Cause::MissingPort(_)) {
                    return Err(failure(f, self.site, true));
                }

                for entry in &entries {
                    if let Err(f) = worker.activate(std::slice::from_ref(entry), &ports)
                        && !matches!(f.cause, Cause::MissingPort(_))
                    {
                        return Err(failure(f, self.site, true));
                    }
                }
            }
        }

        Ok(Prepared { program: self, image, fixed: fixed.clone() })
    }
}

impl Prepared<'_> {
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            prepared: self,
            machine: self.image.worker(),
            values: vec![],
            realization: Default::default(),
            occurrence: 0,
            ports: vec![None; self.program.plan.ports.len()],
            entries: vec![],
        }
    }
}

impl Worker<'_> {
    fn bind(&mut self, mut read: impl FnMut(InputId) -> Option<Data>) -> Result<(), Issue> {
        self.machine.evidence.clear();

        let p = self.prepared.program;

        for &id in &p.graph.ports {
            let port = &mut self.ports[id.0 as usize];

            *port = read(id).or_else(|| p.graph.defaults.get(&id).cloned());

            if let Some(&v) = self.prepared.fixed.get(&id)
                && port.as_ref().and_then(|v| cell(v, p.site).ok()) != Some(v)
            {
                return Err(Issue::new(p.site, E::Existing(Code::UnprovenRequirement)));
            }
        }

        p.targets(&self.ports, &mut self.entries);

        Ok(())
    }

    fn run(
        &mut self,
        read: impl FnMut(InputId) -> Option<Data>,
    ) -> Result<impl Iterator<Item = (RootId, Data)> + '_, Issue> {
        self.bind(read)?;
        self.activate(self.occurrence)?;

        let p = self.prepared.program;
        let start = self.values.len() - 1 - p.roots.len();

        Ok(p.roots.iter().map(|x| x.0).zip(self.values.drain(start..)))
    }

    fn activate(&mut self, occurrence: u64) -> Result<(), Issue> {
        let p = self.prepared.program;

        self.machine
            .activate_with(
                &self.entries,
                &|i, bounds| {
                    self.ports.get(i)?.clone().or_else(|| {
                        let j = p.draws.binary_search_by_key(&i, |d| d.port).ok()?;

                        millrace_runtime::model_draw(self.realization, occurrence, p.draws[j], bounds)
                    })
                },
                &mut self.values,
            )
            .map_err(|f| failure(f, p.site, false))
    }

    pub(super) fn fold_samples<A>(
        &mut self,
        inputs: &BTreeMap<InputId, Data>,
        occurrences: std::ops::Range<u64>,
        mut acc: A,
        mut add: impl FnMut(&mut A, u64, &[Data]) -> Result<(), Issue>,
    ) -> Result<A, Issue> {
        self.bind(|id| inputs.get(&id).cloned())?;

        let n = self.prepared.program.roots.len();

        for occurrence in occurrences {
            self.activate(occurrence)?;

            let start = self.values.len() - 1 - n;

            add(&mut acc, occurrence, &self.values[start..start + n])?;
        }

        Ok(acc)
    }

    pub fn values(&mut self, inputs: &BTreeMap<InputId, Data>) -> Result<BTreeMap<RootId, Data>, Issue> {
        Ok(self.run(|id| inputs.get(&id).cloned())?.collect())
    }

    pub fn evaluate(&mut self, inputs: &BTreeMap<InputId, Cell>) -> Result<BTreeMap<RootId, Cell>, Issue> {
        let site = self.prepared.program.site;

        let result: Result<_, Issue> = self
            .run(|id| inputs.get(&id).copied().map(data))?
            .map(|(id, v)| Ok((id, cell(&v, site)?)))
            .collect();

        // Projection to a scalar is part of the call's success boundary.
        if result.is_err() {
            self.machine.evidence.clear();
        }

        result
    }
}

mod finite;
