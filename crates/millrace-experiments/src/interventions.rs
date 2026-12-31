//! Prepare the baseline once. Stream one changed trajectory at a time.
//! All arms use the same observation and integration boundaries.
use crate::network::{Divergence, Measure, first_difference};
use millrace_backend::dynamics::Kernels;
use millrace_compilation::dynamics::compile_scenario;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_model_ir::dynamics::ScenarioIr;
pub use millrace_model_ir::interventions::{Arm, Edit, Target};
use millrace_runtime::dynamics::Run;
use millrace_stochastic::CustomLaw;
use millrace_symbols::dynamics::Payload;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

struct Path {
    initial: Arc<DynamicPlan>,
    switches: Vec<(u64, Arc<DynamicPlan>)>,
}

pub struct Prepared {
    baseline: Path,
    variants: Vec<(Arm, Path)>,
    ticks: Vec<u64>,
    measures: Vec<Measure>,
    distinct_plans: usize,
}

fn exists(s: &ScenarioIr, t: Target) -> bool {
    match t {
        Target::Deadline(id) => s.events.iter().any(|e| e.id == id),
        Target::Input(id) => s.events.iter().any(|e| e.id == id && e.fields.len() == 1),
        Target::Fee(i) => (i as usize) < s.market.venues.len(),
        Target::Policy(i) => s.network.as_ref().is_some_and(|p| (i as usize) < p.responses.len()),
    }
}

// A pool lives for one compilation of one scenario. The key contains
// exactly the edits currently in force, independent of arm name or tick.
// Retain full bytes for equality, then drop keys before evaluation.
struct Pool<'a> {
    base: &'a ScenarioIr,
    entries: BTreeMap<Vec<u8>, Arc<DynamicPlan>>,
    limit: usize,
}

impl Pool<'_> {
    fn plan(
        &mut self,
        group: Option<u64>,
        fixed: &BTreeMap<Target, &Edit>,
        responses: &BTreeMap<u32, &millrace_expression_ir::network::Response>,
    ) -> Result<Arc<DynamicPlan>, Failure> {
        let key = bincode::serialize(&(group, fixed, responses)).map_err(|_| Fault::Revision)?;

        if let Some(plan) = self.entries.get(&key) {
            return Ok(Arc::clone(plan));
        }

        if self.entries.len() >= self.limit {
            return Err(Fault::Exhausted.into());
        }

        let mut s = self.base.clone();

        if let Some(group) = group {
            s.realisation.group = group;
        }

        for &edit in fixed.values() {
            match *edit {
                Edit::Deadline { event, occurred, at } => {
                    let e = s.events.iter_mut().find(|e| e.id == event).unwrap();

                    e.at = at;
                    e.occurred = occurred;
                }
                Edit::Input { event, value } => {
                    s.events.iter_mut().find(|e| e.id == event).unwrap().fields = Payload::Scalar(value)
                }
                Edit::Fee { venue, per_lot } => s.market.venues[venue as usize].fee_per_lot = per_lot,
                Edit::Respond { .. } => unreachable!(),
            }
        }

        for (&i, &response) in responses {
            s.network.as_mut().unwrap().responses[i as usize] = response.clone();
        }

        let plan = Arc::new(compile_scenario(s)?);

        self.entries.insert(key, Arc::clone(&plan));

        Ok(plan)
    }
}

fn prepare_arm(pool: &mut Pool<'_>, arm: &Arm, ticks: &[u64]) -> Result<Path, Failure> {
    let s = pool.base;
    let held: BTreeSet<_> = arm.holds.iter().copied().collect();

    if held.len() != arm.holds.len() || held.iter().any(|&t| !exists(s, t)) {
        return Err(Fault::Conflict.into());
    }

    let mut fixed = BTreeMap::new();
    let mut changes = BTreeSet::new();
    let mut policies = vec![];

    for edit in &arm.edits {
        let t = edit.target();

        if held.contains(&t) || !exists(s, t) {
            return Err(Fault::Conflict.into());
        }

        if !changes.insert(t) && !matches!(t, Target::Policy(_)) {
            return Err(Fault::Duplicate.into());
        }

        if let Edit::Respond { after, policy, response } = edit {
            if ticks.binary_search(after).is_err() || Some(after) == ticks.last() {
                return Err(Fault::InvalidTime.into());
            }

            policies.push((*after, *policy, response));
        } else {
            fixed.insert(t, edit);
        }
    }

    let mut declared = BTreeSet::new();

    for group in &arm.coupled {
        let unique: BTreeSet<_> = group.iter().copied().collect();

        if unique.len() < 2
            || unique.len() != group.len()
            || !unique.is_subset(&changes)
            || !unique.is_disjoint(&declared)
        {
            return Err(Fault::Conflict.into());
        }

        declared.extend(unique);
    }

    if changes.len() > 1 && declared != changes {
        return Err(Fault::Conflict.into());
    }

    policies.sort_unstable_by_key(|x| (x.0, x.1));

    if policies.windows(2).any(|p| p[0].0 == p[1].0 && p[0].1 == p[1].1) {
        return Err(Fault::Duplicate.into());
    }

    let mut switches = vec![];

    let mut responses = BTreeMap::new();
    let initial = pool.plan(arm.independent_group, &fixed, &responses)?;

    for group in policies.chunk_by(|x, y| x.0 == y.0) {
        for &(_, i, response) in group {
            responses.insert(i, response);
        }

        let next = pool.plan(arm.independent_group, &fixed, &responses)?;

        if next.digest == switches.last().map_or(initial.digest, |p: &(u64, Arc<DynamicPlan>)| p.1.digest) {
            return Err(Fault::Revision.into());
        }

        switches.push((group[0].0, next));
    }

    Ok(Path { initial, switches })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasureDifference {
    pub tick: u64,
    pub index: usize,
    pub baseline: i128,
    pub treatment: i128,
}

pub struct Comparison<'a> {
    pub declaration: &'a Arm,
    pub first: Option<Divergence>,
    pub traced: bool,
    pub first_measure: Option<MeasureDifference>,
    pub reused_through: Option<u64>,
    pub baseline: &'a [i128],
    pub treatment: &'a [i128],
    pub baseline_run: &'a Run<'a>,
    pub treatment_run: &'a Run<'a>,
}

impl Prepared {
    pub fn compile(s: ScenarioIr, arms: Vec<Arm>, ticks: Vec<u64>, measures: Vec<Measure>) -> Result<Self, Failure> {
        let result = Self::compile_bounded(s, arms, ticks, measures, usize::MAX)?;

        if !result.baseline.initial.trace {
            return Err(Fault::Access.into());
        }

        Ok(result)
    }

    pub fn distinct_plans(&self) -> usize {
        self.distinct_plans
    }

    /// The budget includes the baseline and every distinct policy configuration.
    /// Without tracing only sampled differences are available.
    pub fn compile_bounded(
        s: ScenarioIr,
        arms: Vec<Arm>,
        ticks: Vec<u64>,
        measures: Vec<Measure>,
        limit: usize,
    ) -> Result<Self, Failure> {
        if ticks.is_empty()
            || ticks[0] < s.start
            || ticks.windows(2).any(|p| p[0] >= p[1])
            || *ticks.last().unwrap() > i64::MAX as u64
        {
            return Err(Fault::InvalidTime.into());
        }

        if arms.is_empty() || measures.is_empty() {
            return Err(Fault::Missing.into());
        }

        let mut pool = Pool { base: &s, entries: BTreeMap::new(), limit };
        let initial = pool.plan(None, &BTreeMap::new(), &BTreeMap::new())?;
        let mut variants = Vec::with_capacity(arms.len());
        let mut names = BTreeSet::new();
        let mut groups = BTreeSet::from([s.realisation.group]);

        for arm in arms {
            if arm.name.trim().is_empty()
                || !names.insert(arm.name.clone())
                || arm.independent_group.is_some_and(|g| !groups.insert(g))
            {
                return Err(Fault::Duplicate.into());
            }

            let path = prepare_arm(&mut pool, &arm, &ticks)?;

            variants.push((arm, path));
        }

        if measures.iter().any(|m| m.kind(&initial).is_none()) {
            return Err(Fault::Access.into());
        }

        Ok(Self {
            distinct_plans: pool.entries.len(),
            baseline: Path { initial, switches: vec![] },
            variants,
            ticks,
            measures,
        })
    }

    pub fn ticks(&self) -> &[u64] {
        &self.ticks
    }

    pub fn measures(&self) -> &[Measure] {
        &self.measures
    }

    pub fn evaluate<'a, K: Kernels>(
        &'a self,
        laws: &[&'a dyn CustomLaw],
        mut kernels: impl FnMut(&'a DynamicPlan) -> K,
        mut emit: impl FnMut(Comparison<'_>),
    ) -> Result<(), Failure> {
        // Save at most one common prefix, even if policies switch at
        // different times. Never hydrate a changed input or driver plan.
        let shared = |path: &Path| Arc::ptr_eq(&path.initial, &self.baseline.initial);

        let cut = self
            .variants
            .iter()
            .filter(|(_, p)| shared(p))
            .filter_map(|(_, p)| p.switches.first().map(|x| x.0))
            .min();

        let mut base = Run::with_laws(&self.baseline.initial, laws)?;
        let mut baseline = vec![];
        let mut prefix = None;
        let mut worker = kernels(&self.baseline.initial);
        let configuration = worker.configuration();
        let providers = base.provider_identity()?;

        let bind = |worker: &K, run: &Run<'_>| -> Result<(), Fault> {
            if worker.configuration() != configuration || run.provider_identity()? != providers {
                return Err(Fault::Revision);
            }

            Ok(())
        };

        let observe = |r: &Run<'_>, out: &mut Vec<i128>| -> Result<(), Fault> {
            for m in &self.measures {
                out.push(m.observe(r)?);
            }

            Ok(())
        };

        for (i, &tick) in self.ticks.iter().enumerate() {
            base.advance(tick, &mut worker)?;
            observe(&base, &mut baseline)?;

            if cut == Some(tick) {
                prefix = Some((i, base.checkpoint()?));
            }
        }

        bind(&worker, &base)?;
        drop(worker);

        let mut treatment = Vec::with_capacity(baseline.len());

        for (arm, path) in &self.variants {
            treatment.clear();

            let mut worker = kernels(&path.initial);
            let mut swaps = path.switches.iter().peekable();

            let (mut run, start) = if let Some((i, bytes)) = prefix.as_ref().filter(|_| shared(path)) {
                treatment.extend_from_slice(&baseline[..(i + 1) * self.measures.len()]);

                let mut run = Run::restore_with_laws(&path.initial, bytes, laws)?;

                if let Some((_, next)) = swaps.next_if(|p| p.0 == self.ticks[*i]) {
                    run.substitute(run.sequence(), next)?;
                    worker = kernels(next);
                }

                (run, i + 1)
            } else {
                (Run::with_laws(&path.initial, laws)?, 0)
            };

            bind(&worker, &run)?;

            for &tick in &self.ticks[start..] {
                run.advance(tick, &mut worker)?;
                observe(&run, &mut treatment)?;

                if let Some((_, next)) = swaps.next_if(|p| p.0 == tick) {
                    bind(&worker, &run)?;
                    run.substitute(run.sequence(), next)?;
                    worker = kernels(next);
                    bind(&worker, &run)?;
                }
            }

            bind(&worker, &run)?;

            emit(Comparison {
                declaration: arm,
                reused_through: if start == 0 {
                    None
                } else {
                    cut
                },
                traced: self.baseline.initial.trace,
                first: if self.baseline.initial.trace {
                    first_difference(&base, &run)?
                } else {
                    None
                },
                first_measure: baseline
                    .iter()
                    .zip(&treatment)
                    .position(|(a, b)| a != b)
                    .map(|pos| MeasureDifference {
                        tick: self.ticks[pos / self.measures.len()],
                        index: pos % self.measures.len(),
                        baseline: baseline[pos],
                        treatment: treatment[pos],
                    }),
                baseline: &baseline,
                treatment: &treatment,
                baseline_run: &base,
                treatment_run: &run,
            });
        }

        Ok(())
    }
}
