use millrace_execution_ir::{
    ExecutionPlan, PlanOperand as Arg, PlanOperation as Op, PlanOutput, PlanStep, PlanStepId as Id,
};
use std::collections::BTreeMap;

/// A plan can share or split identical pure definitions. Every original
/// step retains its own slot in the mapping. Output demand order, branch
/// guards, operand order, type and diagnostic origin must all agree.
pub struct VerifiedRewrite<'a> {
    original: &'a ExecutionPlan,
    plan: ExecutionPlan,
    mapping: Box<[Id]>,
}
impl VerifiedRewrite<'_> {
    pub fn original(&self) -> &ExecutionPlan {
        self.original
    }
    pub fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }
    pub fn mapping(&self) -> &[Id] {
        &self.mapping
    }
}
fn remap(step: PlanStep, map: &[Id]) -> Option<PlanStep> {
    let arg = |v| {
        Some(match v {
            Arg::Input(i) => Arg::Input(i),
            Arg::Result(i) => Arg::Result(*map.get(i.index())?),
        })
    };
    let operation = match step.operation {
        Op::Binary { op, left, right } => Op::Binary {
            op,
            left: arg(left)?,
            right: arg(right)?,
        },
        Op::Branch {
            guard,
            when_true,
            when_false,
        } => Op::Branch {
            guard: arg(guard)?,
            when_true: arg(when_true)?,
            when_false: arg(when_false)?,
        },
        Op::Floor(x) => Op::Floor(arg(x)?),
        op => op,
    };
    Some(PlanStep { operation, ..step })
}
pub fn verify_rewrite(
    original: &ExecutionPlan,
    plan: ExecutionPlan,
    mapping: Box<[Id]>,
    budget: usize,
) -> Option<VerifiedRewrite<'_>> {
    let work = original
        .steps()
        .len()
        .checked_add(plan.steps().len())?
        .checked_add(original.inputs().len())?
        .checked_add(original.outputs().len())?;
    if work > budget
        || original.inputs() != plan.inputs()
        || mapping.len() != original.steps().len()
        || original.outputs().len() != plan.outputs().len()
        || original.check().is_some()
        || plan.check().is_some()
        || !original.requirements().is_empty()
        || !plan.requirements().is_empty()
    {
        return None;
    }
    let mut accounted = vec![false; plan.steps().len()];
    for (i, &id) in mapping.iter().enumerate() {
        let step = remap(original.steps()[i], &mapping[..i])?;
        if step != *plan.steps().get(id.index())? {
            return None;
        }
        accounted[id.index()] = true;
    }
    if accounted.contains(&false) {
        return None;
    }
    for (a, b) in original.outputs().iter().zip(plan.outputs()) {
        if a.root != b.root || mapping[a.step.index()] != b.step {
            return None;
        }
    }
    Some(VerifiedRewrite {
        original,
        plan,
        mapping,
    })
}
pub fn fuse_repeated_steps(original: &ExecutionPlan, budget: usize) -> Option<VerifiedRewrite<'_>> {
    if original.steps().len() > budget {
        return None;
    }
    let mut positions = BTreeMap::new();
    let mut steps = Vec::new();
    let mut mapping = Vec::with_capacity(original.steps().len());
    for step in original.steps() {
        let new = remap(*step, &mapping)?;
        let id = *positions.entry(new.source).or_insert_with(|| {
            let id = Id(steps.len());
            steps.push(new);
            id
        });
        if steps[id.index()] != new {
            return None;
        }
        mapping.push(id);
    }
    if steps.len() == mapping.len() {
        return None;
    }
    let outputs = original
        .outputs()
        .iter()
        .map(|o| PlanOutput {
            root: o.root,
            step: mapping[o.step.index()],
        })
        .collect();
    let plan = ExecutionPlan::from_parts(original.inputs().into(), steps.into(), outputs)?;
    verify_rewrite(original, plan, mapping.into(), budget)
}
