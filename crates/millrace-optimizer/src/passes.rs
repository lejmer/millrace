//! A single forward simplification and backward demand sweep over a validated
//! exact scalar plan. No expansion, speculation or reassociation.
use millrace_execution_ir::{
    ExecutionPlan, PlanOperand as Arg, PlanOperation as Op, PlanOutput, PlanStep, PlanStepId as Id,
    RequirementCondition as Condition,
};
use millrace_expression_evaluator::arithmetic::{binary, normalise, rational};
use millrace_expression_ir::BinaryOperator as Bin;
use millrace_symbols::{BindingSource, QuantityType, ScalarValue as V, Unit, ValueType};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Through {
    Fold,
    Specialize,
    Fuse,
    Share,
}

pub struct Revision<'a> {
    original: &'a ExecutionPlan,
    plan: ExecutionPlan,
    forward: Box<[Option<Id>]>,
    offsets: Box<[usize]>,
    sources: Box<[Id]>,
    uniform: Box<[bool]>,
}

impl Revision<'_> {
    pub fn original(&self) -> &ExecutionPlan {
        self.original
    }

    pub fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    pub fn destination(&self, old: Id) -> Option<Id> {
        self.forward.get(old.index()).copied().flatten()
    }

    pub fn origins(&self, new: Id) -> &[Id] {
        let i = new.index();

        &self.sources[self.offsets[i]..self.offsets[i + 1]]
    }

    /// Uniform steps require only scalar arithmetic, even on a vector batch.
    pub fn uniform(&self, id: Id) -> bool {
        self.uniform[id.index()]
    }

    pub fn retained_bytes(&self) -> usize {
        self.plan.allocated_bytes()
            + size_of_val(&*self.forward)
            + size_of_val(&*self.offsets)
            + size_of_val(&*self.sources)
            + size_of_val(&*self.uniform)
    }
}

/// A single pinned revision. Equal plans may reuse it even after unrelated
/// source edits. A miss drops the previous entry before allocating a new one.
#[derive(Default)]
pub struct Cache<'a>(Option<(Through, Revision<'a>)>);

impl<'a> Cache<'a> {
    pub fn get(&mut self, plan: &'a ExecutionPlan, through: Through, entries: usize) -> Option<&Revision<'a>> {
        if !fits(plan, entries) {
            return None;
        }

        if !self
            .0
            .as_ref()
            .is_some_and(|(level, r)| *level == through && (std::ptr::eq(plan, r.original) || plan == r.original))
        {
            self.0 = None;
            self.0 = Some((through, optimize(plan, through, entries)?));
        }

        self.0.as_ref().map(|(_, r)| r)
    }
}

fn fits(p: &ExecutionPlan, entries: usize) -> bool {
    [
        p.inputs().len(),
        p.steps().len(),
        p.outputs().len(),
        p.requirements().len(),
    ]
    .into_iter()
    .try_fold(entries, usize::checked_sub)
    .is_some()
}

fn map(op: Op, mut f: impl FnMut(Arg) -> Arg) -> Op {
    match op {
        Op::Binary { op, left, right } => Op::Binary { op, left: f(left), right: f(right) },
        Op::Floor(a) => Op::Floor(f(a)),
        Op::Branch { guard, when_true, when_false } => Op::Branch {
            guard: f(guard),
            when_true: f(when_true),
            when_false: f(when_false),
        },
        literal => literal,
    }
}

fn remap(a: Arg, ids: &[Id]) -> Arg {
    match a {
        Arg::Result(id) => Arg::Result(ids[id.index()]),
        _ => a,
    }
}

fn value(op: Op, read: impl Fn(Arg) -> Option<V>) -> Option<V> {
    match op {
        Op::One => Some(V::Integer(1)),
        Op::Zero(_) => Some(V::Integer(0)),
        Op::Binary { op, left, right } => binary(op, read(left)?, read(right)?).ok(),
        Op::Floor(arg) => Some(V::Integer(rational(read(arg)?).ok()?.floor())),
        Op::Branch { guard, when_true, when_false } => match read(guard)? {
            V::Boolean(true) => read(when_true),
            V::Boolean(false) => read(when_false),
            _ => None,
        },
    }
}

fn identity(op: Op, read: impl Fn(Arg) -> Option<V>, level: Through) -> Option<Arg> {
    if level >= Through::Specialize
        && let Op::Branch { guard, when_true, when_false } = op
    {
        return match read(guard)? {
            V::Boolean(true) => Some(when_true),
            V::Boolean(false) => Some(when_false),
            _ => None,
        };
    }

    if level >= Through::Fuse
        && let Op::Binary { op, left, right } = op
    {
        let is = |a, n: i64| read(a).is_some_and(|v| rational(v) == Ok(n.into()));

        // Never elide the potentially failing side of x*0 or x-x.
        match op {
            Bin::Add | Bin::Subtract if is(right, 0) => return Some(left),
            Bin::Add if is(left, 0) => return Some(right),
            Bin::Multiply | Bin::Divide if is(right, 1) => return Some(left),
            Bin::Multiply if is(left, 1) => return Some(right),
            _ => {}
        }
    }

    None
}

/// Input must come from execution lowering. A failed fold remains a runtime
/// operation at the same demand site. None means retain the original plan.
pub fn optimize(original: &ExecutionPlan, level: Through, entries: usize) -> Option<Revision<'_>> {
    if !fits(original, entries) {
        return None;
    }

    millrace_type_checker::check_scalar_steps(original).ok()?;

    let n = original.steps().len();
    let mut ids = Vec::with_capacity(n);
    let mut steps = Vec::<PlanStep>::with_capacity(n);
    let mut constants = Vec::with_capacity(n);
    let mut table = HashMap::new();

    for &step in original.steps() {
        let mut operation = map(step.operation, |a| remap(a, &ids));

        let read = |a| match a {
            Arg::Input(i) => {
                let binding = original.inputs()[i.index()].binding;

                if let BindingSource::Fixed(v) = binding.source {
                    binding.validate().ok()?;

                    normalise(v, binding.ty).ok()
                } else {
                    None
                }
            }
            Arg::Result(i) => constants[i.index()],
        };

        if let Some(Arg::Result(id)) = identity(operation, read, level)
            && steps[id.index()].ty == step.ty
        {
            ids.push(id);
            continue;
        }

        let fixed = value(operation, read).and_then(|v| normalise(v, step.ty).ok());

        if let ValueType::Quantity(q) = step.ty
            && let Some(v) = fixed
        {
            let r = rational(v).ok()?;

            if r == 0.into() && !matches!(q.unit, Unit::Price(..) | Unit::SharesPerLot(_)) {
                operation = Op::Zero(q)
            } else if q == QuantityType::rational(Unit::Scalar) && r == 1.into() {
                operation = Op::One
            }
        }

        let id = Id(steps.len());

        // A failing operation cannot borrow a different diagnostic identity.
        if level >= Through::Share {
            let fallible = matches!(
                operation,
                Op::Binary {
                    op: Bin::Add | Bin::Subtract | Bin::Multiply | Bin::Divide,
                    ..
                }
            );

            let source = (fixed.is_none() && fallible).then_some(step.source);
            let existing = *table.entry((source, operation, step.ty)).or_insert(id);

            if existing != id {
                ids.push(existing);
                continue;
            }
        }

        ids.push(id);
        constants.push(fixed);
        steps.push(PlanStep { operation, ..step });
    }

    let mut live = vec![false; steps.len()];

    let mut outputs = original
        .outputs()
        .iter()
        .map(|o| {
            let step = ids[o.step.index()];

            live[step.index()] = true;

            PlanOutput { step, ..*o }
        })
        .collect::<Vec<_>>();

    let mut checks = original.requirements().to_vec();

    let mark = |a| {
        if let Arg::Result(i) = a {
            live[i.index()] = true
        }

        a
    };

    visit_checks(&mut checks, |a| remap(a, &ids));
    visit_checks(&mut checks, mark);

    for i in (0..steps.len()).rev() {
        if live[i] {
            map(steps[i].operation, |a| {
                if let Arg::Result(i) = a {
                    live[i.index()] = true
                }

                a
            });
        }
    }

    let mut compact = vec![Id(0); steps.len()];
    let mut uniform = Vec::new();
    let mut pos = 0;

    steps.retain_mut(|step| {
        let i = pos;

        pos += 1;

        if !live[i] {
            return false;
        }

        compact[i] = Id(uniform.len());
        step.operation = map(step.operation, |a| remap(a, &compact));
        uniform.push(constants[i].is_some());

        true
    });

    for out in &mut outputs {
        out.step = compact[out.step.index()]
    }

    visit_checks(&mut checks, |a| remap(a, &compact));

    let mut plan = ExecutionPlan::from_parts(original.inputs().into(), steps.into(), outputs.into())?
        .with_requirements(checks.into())?;

    if let Some(check) = original.check() {
        plan = plan.with_check(check.clone())?
    }

    millrace_type_checker::check_scalar_steps(&plan).ok()?;

    let mut offsets = vec![0; plan.steps().len() + 1];

    let forward = ids
        .iter()
        .map(|id| {
            let i = id.index();

            if !live[i] {
                return None;
            }

            offsets[compact[i].index() + 1] += 1;

            Some(compact[i])
        })
        .collect::<Box<[_]>>();

    for i in 1..offsets.len() {
        offsets[i] += offsets[i - 1]
    }

    let mut sources = vec![Id(0); *offsets.last()?];

    for (old, id) in forward.iter().enumerate().rev() {
        if let Some(id) = id {
            let offset = &mut offsets[id.index() + 1];

            *offset -= 1;
            sources[*offset] = Id(old);
        }
    }

    offsets.rotate_left(1);
    *offsets.last_mut()? = sources.len();

    Some(Revision {
        original,
        plan,
        forward,
        offsets: offsets.into(),
        sources: sources.into(),
        uniform: uniform.into(),
    })
}

fn visit_checks(checks: &mut [millrace_execution_ir::RequirementPlan], mut f: impl FnMut(Arg) -> Arg) {
    for r in checks {
        if let Condition::Check { guard, left, right, .. } = &mut r.condition {
            *guard = guard.map(&mut f);
            *left = f(*left);
            *right = right.map(&mut f);
        }
    }
}
