//! Path-sensitive abstract execution for one information bit. Track the
//! named origin for depends_on, or the complement of the allowlist for
//! depends_only_on. A decision contributes even when both arms are literals.
use super::{Action, Data, FlowCheck, Operation as Op, Result, RoutineError, Routines, Statement, Type};
use millrace_expression_ir::routine::{Builtin, FlowSource, Slot};
use std::sync::Arc;

type Terms = Vec<(Slot, bool)>;

#[derive(Clone, Copy, Default)]
enum Known {
    #[default]
    Unknown,
    Literal(bool),
    Test(Slot, bool),
    Callable(usize),
}

#[derive(Clone, Default)]
struct Value {
    marked: bool,
    known: Known,
    fields: Option<Arc<[Value]>>,
    control: bool,
}

impl Value {
    fn with_choice(mut self, choice: bool) -> Self {
        self.control |= choice;
        self.marked |= choice;

        self
    }
}

#[derive(Clone, Default)]
enum Exit {
    #[default]
    Next,
    Return(Value),
    Yield(Value, usize),
    Checked(bool),
}

#[derive(Clone)]
struct State {
    slots: Vec<Value>,
    constants: Vec<(usize, Slot)>,
    facts: Terms,
    control: bool,
    exit: Exit,
}

impl State {
    fn assume(&mut self, slot: Slot, desired: bool) -> bool {
        match self.slots[slot].known {
            Known::Literal(value) => return value == desired,
            Known::Test(id, same) => {
                let test = (id, same == desired);

                if let Some(old) = self.facts.iter().find(|f| f.0 == id) {
                    return old == &test;
                }

                self.facts.push(test);
            }
            _ => {}
        }

        self.slots[slot].known = Known::Literal(desired);

        true
    }
}

struct Probe<'a> {
    program: &'a Routines,
    site: &'a Statement,
    test: &'a FlowCheck,
    remaining: &'a mut usize,
    writes: Vec<u8>,
}

// Only single-assignment slots may be reused at the eventual check site.
// A copy of a mutable local can outlive the value currently in that slot.
fn writes(body: &[Statement], counts: &mut [u8]) {
    for s in body {
        match &s.action {
            Action::Set(dst, _) => counts[*dst] = counts[*dst].saturating_add(1),
            Action::If { yes, no, .. } => {
                writes(yes, counts);
                writes(no, counts);
            }
            Action::Block { result, body } => {
                counts[*result] = counts[*result].saturating_add(1);
                writes(body, counts);
            }
            Action::While { body, .. } | Action::For { body, .. } => writes(body, counts),
            _ => {}
        }
    }
}

pub(super) fn violations(
    program: &Routines,
    root: usize,
    site: &Statement,
    test: &FlowCheck,
    remaining: &mut usize,
) -> Result<Vec<Terms>> {
    let routine = &program.entries[root];
    let mut counts = vec![0; routine.slots.len()];

    counts[..routine.parameters.len()].fill(1);
    writes(&routine.body, &mut counts);

    let probe = &mut Probe { program, site, test, remaining, writes: counts };
    let mut state = probe.frame(root)?;

    for (i, (_, ty, _)) in routine.parameters.iter().enumerate() {
        state.slots[i].marked = probe.marked(FlowSource::Parameter(i));

        if *ty == Type::Bool && probe.writes[i] == 1 {
            state.slots[i].known = Known::Test(i, true);
        }
    }

    let exits = probe.run(root, &routine.body, vec![state], 0, 0)?;
    let mut passed = Vec::new();
    let mut failed = Vec::new();
    let mut skipped = false;

    for state in exits {
        match state.exit {
            Exit::Checked(true) => passed.push(state.facts),
            Exit::Checked(false) => failed.push(state.facts),
            _ => skipped = true,
        }
    }

    if failed.is_empty() {
        return Ok(vec![]);
    }

    if test.proof || (!skipped && passed.is_empty()) {
        return Err(RoutineError::Information(site.site));
    }

    if passed.is_empty() {
        return Ok(vec![vec![]]);
    }

    // Retain only predicates needed to distinguish a forbidden path
    // from a legal one. Opaque conditional callees fail closed.
    for terms in &mut failed {
        let mut required = vec![];

        for ok in &passed {
            probe.charge(terms.len() + ok.len())?;

            let witness = terms
                .iter()
                .find(|(slot, v)| ok.contains(&(*slot, !*v)))
                .ok_or(RoutineError::Information(site.site))?;

            if !required.contains(witness) {
                required.push(*witness);
            }
        }

        if required.len() > 48 {
            return Err(RoutineError::Limit(site.site));
        }

        *terms = required;
    }

    failed.sort_unstable();
    failed.dedup();

    Ok(failed)
}

impl<'a> Probe<'a> {
    fn charge(&mut self, n: usize) -> Result<()> {
        *self.remaining = self.remaining.checked_sub(n).ok_or(RoutineError::Limit(self.site.site))?;

        Ok(())
    }

    fn marked(&self, origin: FlowSource) -> bool {
        self.test.sources.contains(&origin) != self.test.only
    }

    fn frame(&mut self, id: usize) -> Result<State> {
        let count = self.program.entries[id].slots.len();

        self.charge(count + 1)?;

        Ok(State {
            slots: vec![Value::default(); count],
            constants: vec![],
            control: false,
            facts: vec![],
            exit: Exit::Next,
        })
    }

    fn run(
        &mut self,
        id: usize,
        body: &[Statement],
        mut paths: Vec<State>,
        depth: usize,
        nesting: usize,
    ) -> Result<Vec<State>> {
        if depth + nesting > 32 {
            return Err(RoutineError::Limit(self.site.site));
        }

        for statement in body {
            if paths.iter().all(|s| !matches!(s.exit, Exit::Next)) {
                break;
            }

            let mut next = Vec::new();

            for mut state in paths {
                self.charge(1)?;

                if !matches!(state.exit, Exit::Next) {
                    next.push(state);
                    continue;
                }

                match &statement.action {
                    Action::Set(dst, op) => {
                        if let Op::Call { callee, arguments } = op {
                            let Known::Callable(target) = state.slots[*callee].known else {
                                return Err(RoutineError::Information(self.site.site));
                            };

                            self.invoke(
                                id,
                                *dst,
                                target,
                                arguments,
                                state.slots[*callee].marked,
                                state,
                                depth,
                                nesting,
                                &mut next,
                            )?;

                            continue;
                        }

                        if let Op::Constant(target) = op {
                            self.invoke(id, *dst, *target, &[], false, state, depth, nesting, &mut next)?;
                            continue;
                        }

                        let v = self.eval(id, &state, op)?;

                        self.store(id, *dst, v, &mut state, depth);
                    }
                    Action::Information(test) if depth == 0 && std::ptr::eq(statement, self.site) => {
                        let depends = state.slots[test.value].marked || state.control;

                        state.exit = Exit::Checked(depends ^ test.only ^ test.negated);
                    }
                    Action::Information(_) => {}
                    Action::Assert(slot, _) => {
                        if !state.assume(*slot, true) {
                            continue;
                        }
                    }
                    Action::Return(slot) => {
                        state.exit = Exit::Return(state.slots[*slot].clone().with_choice(state.control))
                    }
                    Action::Yield(slot, hops) => {
                        state.exit = Exit::Yield(state.slots[*slot].clone().with_choice(state.control), *hops)
                    }
                    Action::Block { result, body } => {
                        let outer = state.control;
                        let mut cases = self.run(id, body, vec![state], depth, nesting + 1)?;
                        let joined = cases.iter().all(|s| matches!(s.exit, Exit::Yield(_, 0)));

                        for mut s in cases.drain(..) {
                            match std::mem::take(&mut s.exit) {
                                Exit::Yield(v, 0) => {
                                    s.slots[*result] = v;

                                    if joined {
                                        s.control = outer;
                                    }
                                }
                                Exit::Yield(v, k) => s.exit = Exit::Yield(v, k - 1),
                                other => s.exit = other,
                            }

                            next.push(s);
                        }

                        continue;
                    }
                    Action::If { test, yes, no } => {
                        let outer = state.control;
                        let first = next.len();

                        let is_clause = depth == 0
                            && self.test.guard == Some(*test)
                            && yes.iter().any(|s| std::ptr::eq(s, self.site));

                        for (desired, arm) in [(true, yes), (false, no)] {
                            self.charge(state.slots.len() + state.facts.len())?;

                            let mut branch = state.clone();

                            if !branch.assume(*test, desired) {
                                continue;
                            }

                            if !is_clause {
                                branch.control |= branch.slots[*test].marked;
                            }

                            next.extend(self.run(id, arm, vec![branch], depth, nesting + 1)?);
                        }

                        if next[first..].iter().all(|s| matches!(s.exit, Exit::Next)) {
                            for s in &mut next[first..] {
                                s.control = outer;
                            }
                        }

                        continue;
                    }
                    Action::While { .. } | Action::For { .. } => return Err(RoutineError::Information(self.site.site)),
                }

                next.push(state);
            }

            if next.len() > 256 {
                return Err(RoutineError::Limit(self.site.site));
            }

            paths = next;
        }

        Ok(paths)
    }

    fn store(&self, id: usize, dst: Slot, mut v: Value, state: &mut State, depth: usize) {
        if depth == 0
            && self.writes[dst] == 1
            && self.program.entries[id].slots[dst] == Type::Bool
            && matches!(v.known, Known::Unknown)
        {
            v.known = Known::Test(dst, true);
        }

        state.slots[dst] = v.with_choice(state.control);
    }

    #[allow(clippy::too_many_arguments)]
    fn invoke(
        &mut self,
        id: usize,
        dst: Slot,
        target: usize,
        args: &[Slot],
        choice: bool,
        state: State,
        depth: usize,
        nesting: usize,
        out: &mut Vec<State>,
    ) -> Result<()> {
        let mut frame = self.frame(target)?;

        for (&slot, arg) in args.iter().zip(&mut frame.slots) {
            *arg = state.slots[slot].clone();
        }

        frame.facts = state.facts.clone();

        let body = &self.program.entries[target].body;

        for result in self.run(target, body, vec![frame], depth + 1, nesting)? {
            let Exit::Return(value) = result.exit else {
                return Err(RoutineError::Information(self.site.site));
            };

            self.charge(state.slots.len() + result.facts.len())?;

            let mut s = state.clone();

            s.facts = result.facts;

            let mut v = value.with_choice(choice);

            if depth == 0
                && self.writes[dst] == 1
                && !self.program.entries[target].callable
                && self.program.entries[id].slots[dst] == Type::Bool
            {
                if let Some((_, first)) = s.constants.iter().find(|(i, _)| *i == target) {
                    v.known = s.slots[*first].known;
                } else {
                    s.constants.push((target, dst));
                }
            }

            self.store(id, dst, v, &mut s, depth);
            out.push(s);
        }

        Ok(())
    }

    fn eval(&mut self, id: usize, state: &State, op: &Op) -> Result<Value> {
        let slots = &state.slots;
        let mut v = Value::default();

        match op {
            Op::Origin | Op::Literal(_) => match op {
                Op::Literal(Data::Bool(b)) => v.known = Known::Literal(*b),
                Op::Literal(Data::Callable(i)) => v.known = Known::Callable(*i),
                _ => {}
            },
            Op::Interpret { model, .. } => v.marked = slots[*model].marked,
            Op::Bind { model, values } => {
                self.charge(values.len())?;
                v.marked = slots[*model].marked || values.iter().any(|(_, i)| slots[*i].marked);
            }
            Op::IntegerDraw { low, high, .. } => {
                v.marked = self.marked(FlowSource::Definition(id)) || slots[*low].marked || slots[*high].marked;
            }
            Op::Port(_) => v.marked = self.marked(FlowSource::Definition(id)),
            Op::Copy(i) | Op::Wrap(i) | Op::Payload(i) => v = slots[*i].clone(),
            Op::PerSecond(i) | Op::Present(i) => v.marked = slots[*i].marked,
            Op::Field(i, field) => {
                let record = &slots[*i];

                v = if let Some(fields) = &record.fields {
                    fields
                        .get(*field)
                        .ok_or(RoutineError::Invalid(Some(self.site.site)))?
                        .clone()
                        .with_choice(record.control)
                } else {
                    Value { marked: record.marked, ..Default::default() }
                };
            }
            Op::Apply(_, args, _) | Op::Array(_, _, args) | Op::Record(args) | Op::Sequence(args) => {
                self.charge(args.len())?;
                v.marked = args.iter().any(|i| slots[*i].marked);

                if matches!(op, Op::Record(_)) {
                    v.fields = Some(args.iter().map(|i| slots[*i].clone()).collect());
                }

                if matches!(op, Op::Apply(Builtin::Not, _, _)) {
                    v.known = match slots[args[0]].known {
                        Known::Literal(b) => Known::Literal(!b),
                        Known::Test(i, sign) => Known::Test(i, !sign),
                        _ => Known::Unknown,
                    }
                }
            }
            Op::Call { .. } | Op::Constant(_) => unreachable!("handled by invoke"),
        }

        Ok(v)
    }
}
