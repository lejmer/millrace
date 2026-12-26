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
use std::collections::BTreeSet;
use std::sync::Arc;

struct Path {
    initial: Arc<DynamicPlan>,
    switches: Vec<(u64, DynamicPlan)>,
}

pub struct Prepared {
    baseline: Path,
    variants: Vec<(Arm, Path)>,
    ticks: Vec<u64>,
    measures: Vec<Measure>,
}

fn exists(s: &ScenarioIr, t: Target) -> bool {
    match t {
        Target::Deadline(id) => s.events.iter().any(|e| e.id == id),
        Target::Input(id) => s.events.iter().any(|e| e.id == id && e.fields.len() == 1),
        Target::Fee(i) => (i as usize) < s.market.venues.len(),
        Target::Policy(i) => s.network.as_ref().is_some_and(|p| (i as usize) < p.responses.len()),
    }
}

fn prepare_arm(mut s: ScenarioIr, arm: &Arm, ticks: &[u64], baseline: &Arc<DynamicPlan>) -> Result<Path, Failure> {
    let held: BTreeSet<_> = arm.holds.iter().copied().collect();

    if held.len() != arm.holds.len() || held.iter().any(|&t| !exists(&s, t)) {
        return Err(Fault::Conflict.into());
    }

    if let Some(group) = arm.independent_group {
        s.realisation.group = group;
    }

    let mut changes = BTreeSet::new();
    let mut policies = vec![];

    for edit in &arm.edits {
        let t = edit.target();

        if held.contains(&t) || !exists(&s, t) {
            return Err(Fault::Conflict.into());
        }

        if !changes.insert(t) && !matches!(t, Target::Policy(_)) {
            return Err(Fault::Duplicate.into());
        }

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
            Edit::Respond { after, policy, ref response } => {
                if ticks.binary_search(&after).is_err() || Some(&after) == ticks.last() {
                    return Err(Fault::InvalidTime.into());
                }

                policies.push((after, policy, response));
            }
        }
    }

    for group in &arm.coupled {
        let unique: BTreeSet<_> = group.iter().copied().collect();

        if unique.len() < 2 || unique.len() != group.len() || !unique.is_subset(&changes) {
            return Err(Fault::Conflict.into());
        }
    }

    policies.sort_unstable_by_key(|x| (x.0, x.1));

    if policies.windows(2).any(|p| p[0].0 == p[1].0 && p[0].1 == p[1].1) {
        return Err(Fault::Duplicate.into());
    }

    let mut switches = vec![];

    let unchanged = arm.independent_group.is_none() && arm.edits.len() == policies.len();

    let initial = if unchanged {
        Arc::clone(baseline)
    } else if policies.is_empty() {
        return Ok(Path { initial: Arc::new(compile_scenario(s)?), switches });
    } else {
        Arc::new(compile_scenario(s.clone())?)
    };

    for group in policies.chunk_by(|x, y| x.0 == y.0) {
        for &(_, i, r) in group {
            s.network.as_mut().unwrap().responses[i as usize] = r.clone();
        }

        let next = compile_scenario(s.clone())?;

        if next.digest == switches.last().map_or(initial.digest, |p: &(u64, DynamicPlan)| p.1.digest) {
            return Err(Fault::Revision.into());
        }

        switches.push((group[0].0, next));
    }

    Ok(Path { initial, switches })
}

pub struct Comparison<'a> {
    pub declaration: &'a Arm,
    pub first: Option<Divergence>,
    pub reused_through: Option<u64>,
    pub baseline: &'a [i128],
    pub treatment: &'a [i128],
    pub baseline_run: &'a Run<'a>,
    pub treatment_run: &'a Run<'a>,
}

impl Prepared {
    pub fn compile(s: ScenarioIr, arms: Vec<Arm>, ticks: Vec<u64>, measures: Vec<Measure>) -> Result<Self, Failure> {
        if ticks.is_empty()
            || ticks[0] < s.start
            || ticks.windows(2).any(|p| p[0] >= p[1])
            || *ticks.last().unwrap() > 1 << 62
        {
            return Err(Fault::InvalidTime.into());
        }

        if arms.is_empty() || measures.is_empty() {
            return Err(Fault::Missing.into());
        }

        let initial = Arc::new(compile_scenario(s.clone())?);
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

            let path = prepare_arm(s.clone(), &arm, &ticks, &initial)?;

            variants.push((arm, path));
        }

        if !initial.trace || measures.iter().any(|m| m.kind(&initial).is_none()) {
            return Err(Fault::Access.into());
        }

        Ok(Self {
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
                }

                (run, i + 1)
            } else {
                (Run::with_laws(&path.initial, laws)?, 0)
            };

            for &tick in &self.ticks[start..] {
                run.advance(tick, &mut worker)?;
                observe(&run, &mut treatment)?;

                if let Some((_, next)) = swaps.next_if(|p| p.0 == tick) {
                    run.substitute(run.sequence(), next)?;
                }
            }

            emit(Comparison {
                declaration: arm,
                reused_through: if start == 0 {
                    None
                } else {
                    cut
                },
                first: first_difference(&base, &run)?,
                baseline: &baseline,
                treatment: &treatment,
                baseline_run: &base,
                treatment_run: &run,
            });
        }

        Ok(())
    }
}
