use crate::Workspace;
use millrace_base::{Cancellation, Cancelled};
use millrace_binder::{Index, routine::bind_routines};
use millrace_compilation::procedure::{ProcedurePlan, compile_routines, compile_with_order};
use millrace_diagnostics::DiagnosticBag;
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_expression_ir::routine::{Data, Routines};
use millrace_numerics::Fault;
use millrace_numerics::Solution;
use millrace_source::SourceSpan;
use millrace_syntax::Kind as K;
use millrace_vm::procedure::{Cause, Failure, Limits, Machine};
use std::sync::Arc;

pub type Procedures = Result<CheckedModule, Issue>;

pub struct CheckedModule {
    pub plan: ProcedurePlan,
    pub warnings: DiagnosticBag,
}

pub struct Evaluation {
    /// Type of the selected root, including its declared measure and shape.
    pub ty: millrace_symbols::Type,
    pub value: Data,
    pub solves: Vec<(SourceSpan, Solution)>,
}

pub fn warnings(solves: &[(SourceSpan, Solution)]) -> impl Iterator<Item = Issue> + '_ {
    solves
        .iter()
        .filter(|(_, s)| s.warning)
        .map(|(site, s)| Issue::rank_loss(*site, s.shape, s.rank))
}

pub fn failure(f: Failure, site: SourceSpan) -> Issue {
    let code = match f.cause {
        Cause::ConstantCycle => E::Cycle,
        Cause::Static | Cause::Contract => E::Contract,
        Cause::Limit | Cause::Numeric(Fault::Limit) => E::ResourceLimit,
        Cause::Numeric(Fault::Accuracy | Fault::Rank | Fault::Column(_)) => E::Solver,
        Cause::Numeric(_) => E::Domain,
        Cause::MissingPort(_) => E::Missing,
        Cause::Invalid => E::InvalidCall,
    };

    let reason = f.site.unwrap_or(site);

    if reason.source() != site.source() {
        Issue::new(site, code).with_related(reason)
    } else {
        Issue::new(reason, code)
    }
}

pub(crate) fn compile(ir: &Routines, site: SourceSpan) -> Result<ProcedurePlan, Issue> {
    compile_routines(ir).map_err(|e| e.diagnostic(site))
}

pub(crate) fn evaluate_group(ir: &Routines, entries: &[usize], site: SourceSpan) -> Result<Vec<Data>, Issue> {
    let plan = compile(ir, site)?;
    let mut vm = Machine::prepare(&plan, Limits::default()).ok_or_else(|| Issue::new(site, E::ResourceLimit))?;

    vm.activate(entries, &[]).map_err(|e| failure(e, site))
}

pub fn evaluate(ir: &Routines, site: SourceSpan) -> Result<Data, Issue> {
    run(ir, site).map(|result| result.value)
}

fn run(ir: &Routines, site: SourceSpan) -> Result<Evaluation, Issue> {
    let plan = compile(ir, site)?;
    let mut vm = Machine::prepare(&plan, Limits::default()).ok_or_else(|| Issue::new(site, E::ResourceLimit))?;
    let value = vm.evaluate(plan.roots[0].1, &[]).map_err(|e| failure(e, site))?;

    Ok(Evaluation {
        ty: plan.routines[plan.roots[0].1].result.clone(),
        value,
        solves: vm.evidence,
    })
}

fn check(index: &Index, module: &str) -> Procedures {
    let tree = index.tree(module).expect("indexed module");
    let site = tree.roots().next().unwrap().span();
    let roots = millrace_binder::routine::module_roots(index, module);
    let ir = bind_routines(index, &roots)?;
    let mut constants = vec![];

    let plan = compile_with_order(&ir, |i| {
        if let Some(id) = roots.get(i)
            && index.node(id).is_some_and(|n| n.kind() == K::Constant)
        {
            constants.push(i);
        }
    })
    .map_err(|e| e.diagnostic(site))?;

    let mut reports = millrace_type_checker::routine::collection_warnings(&plan);

    if !constants.is_empty() {
        let mut vm = Machine::prepare(&plan, Limits::default()).ok_or_else(|| Issue::new(site, E::ResourceLimit))?;

        vm.check_constants(constants, |i, evidence| {
            let use_site = index.node(&roots[i]).unwrap().name().unwrap().span();

            reports.extend(warnings(evidence).map(|w| {
                if w.span.source() == use_site.source() {
                    w
                } else {
                    w.at_use(use_site)
                }
            }));
        })
        .map_err(|(i, e)| failure(e, index.node(&roots[i]).unwrap().name().unwrap().span()))?;
    }

    Ok(CheckedModule { plan, warnings: reports.into_iter().collect() })
}

impl Workspace {
    pub fn procedures(&self, module: &str, c: &dyn Cancellation) -> Result<Option<Arc<Procedures>>, Cancelled> {
        let index = self.index(c)?;

        if !index.modules.contains_key(module) {
            return Ok(None);
        }

        let answer = self.procedures.lock().unwrap().entry(module.to_owned()).or_default().clone();

        answer
            .get(c, |stop| {
                stop.check()?;

                Ok(check(&index, module))
            })
            .map(Some)
    }

    pub fn evaluate(&self, module: &str, name: &str) -> Result<Data, Issue> {
        self.evaluate_with_evidence(module, name).map(|e| e.value)
    }

    pub fn evaluate_with_evidence(&self, module: &str, name: &str) -> Result<Evaluation, Issue> {
        let index = self.index(&|| false).unwrap();
        let tree = index.tree(module).expect("indexed module");
        let site = tree.roots().next().unwrap().span();

        let (ir, origin) = selected(&index, module, name, site)?;

        run(&ir, origin)
    }

    /// Select an open function for repeated typed calls. Keep it separate
    /// from closed roots, which the VM can evaluate with no arguments.
    pub fn selected_function(
        &self,
        module: &str,
        name: &str,
        site: SourceSpan,
        stop: &dyn Cancellation,
    ) -> Result<(ProcedurePlan, usize), Issue> {
        let index = self.index(stop).map_err(|_| Issue::new(site, E::ResourceLimit))?;

        let id = index
            .resolve(module, name)
            .ok_or_else(|| Issue::source(site, E::Unknown, name))?;

        let node = index.node(&id).ok_or_else(|| Issue::source(site, E::Unknown, name))?;

        if node.kind() != K::Function {
            return Err(Issue::source(node.significant_span(), E::InvalidCall, name));
        }

        let ir = bind_routines(&index, std::slice::from_ref(&id))?;
        let plan = compile(&ir, node.significant_span())?;
        let qualified = id.qualified();

        let entry = plan
            .routines
            .iter()
            .position(|f| f.name.as_ref() == qualified)
            .ok_or_else(|| Issue::new(site, E::InvalidCall))?;

        Ok((plan, entry))
    }

    /// Resolve just the requested closed root and reachable callees.
    /// Returned callable IDs are local to this plan.
    pub fn selected_procedure(
        &self,
        module: &str,
        name: &str,
        site: SourceSpan,
        stop: &dyn Cancellation,
    ) -> Result<ProcedurePlan, Issue> {
        let index = self.index(stop).map_err(|_| Issue::new(site, E::ResourceLimit))?;

        let (ir, origin) = selected(&index, module, name, site)?;

        compile(&ir, origin)
    }
}

fn selected(index: &Index, module: &str, name: &str, site: SourceSpan) -> Result<(Routines, SourceSpan), Issue> {
    let id = index
        .resolve(module, name)
        .ok_or_else(|| Issue::source(site, E::Unknown, name))?;

    let n = index.node(&id).ok_or_else(|| Issue::source(site, E::Unknown, name))?;

    if !matches!(n.kind(), K::Constant | K::Predicate | K::Function) {
        return Err(Issue::source(n.significant_span(), E::InvalidCall, name));
    }

    let ir = bind_routines(index, &[id])?;

    if ir.roots.is_empty() {
        return Err(Issue::source(n.significant_span(), E::InvalidCall, name));
    }

    Ok((ir, n.significant_span()))
}
