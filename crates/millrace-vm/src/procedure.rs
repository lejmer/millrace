mod collections;
#[cfg(test)]
mod invariants;
mod materialize;
mod records;

use crate::intrinsic::{apply, int, item, length, number};
use millrace_bytecode::procedure::Instruction as I;
use millrace_bytecode_emitter::procedure::emit_procedures;
use millrace_bytecode_verifier::procedure::{Verified, verify_procedures};
use millrace_execution_ir::procedure::{ProcedurePlan, Step};
use millrace_expression_ir::routine::{Builtin as B, Data as V, Operation as Op, View};
use millrace_numerics::{Array, Fault, Number, Shape, Solution, SolveBudget};
use millrace_source::SourceSpan;
use millrace_symbols::{Axis, Type};
use std::sync::Arc;

#[derive(Debug)]
pub struct Failure {
    pub site: Option<SourceSpan>,
    pub cause: Cause,
}

#[derive(Debug)]
pub enum Cause {
    Numeric(Fault),
    Contract,
    Static,
    Limit,
    Invalid,
    ConstantCycle,
    MissingPort(usize),
}

impl From<Fault> for Cause {
    fn from(f: Fault) -> Self {
        if f == Fault::Limit {
            Self::Limit
        } else {
            Self::Numeric(f)
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub depth: usize,
    pub work: usize,
    pub instructions: usize,
    pub solve: SolveBudget,
    /// Total result elements, certificates and residuals retained in this evaluation.
    pub evidence_entries: usize,
    /// Maximum simultaneous slots across the entire call stack.
    pub registers: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: usize::MAX,
            work: usize::MAX,
            instructions: usize::MAX,
            solve: Default::default(),
            evidence_entries: usize::MAX,
            registers: usize::MAX,
        }
    }
}

/// Immutable verified instructions. Each worker owns its own storage.
#[derive(Clone)]
pub struct Image<'p> {
    code: Arc<Verified<'p>>,
    limits: Limits,
    fixed: Option<Arc<[(usize, V)]>>,
}

impl<'p> Image<'p> {
    pub fn prepare(plan: &'p ProcedurePlan, limits: Limits) -> Option<Self> {
        let code = verify_procedures(emit_procedures(plan, limits.instructions)?)?;

        Some(Self { code: Arc::new(code), fixed: None, limits })
    }

    /// Only values computed by this verified image with no ports supplied
    /// may survive a change of activation. Never accept caller-supplied values.
    pub fn precompute(mut self, entries: &[usize]) -> Result<Self, Failure> {
        if !entries.is_empty() {
            let values = self.worker().activate(entries, &[])?;

            self.fixed = Some(entries.iter().copied().zip(values).collect());
        }

        Ok(self)
    }

    pub fn worker(&self) -> Machine<'p> {
        let mut machine = Machine::worker_for(self.code.clone(), self.limits);

        if let Some(fixed) = &self.fixed {
            machine.constants.reserve(fixed.len());

            for (id, value) in fixed.iter() {
                machine.positions[*id] = machine.constants.len() + 2;
                machine.constants.push(value.clone());
            }

            machine.fixed = machine.constants.len();
        }

        machine
    }
}

pub struct Machine<'p> {
    code: Arc<Verified<'p>>,
    limits: Limits,
    registers: Vec<Option<V>>,
    frames: Vec<Frame>,
    loops: Vec<Counter>,
    // Zero = absent, one = active. Other values index the packed cache.
    positions: Vec<usize>,
    touched: Vec<usize>,
    constants: Vec<V>,
    records: Option<Box<records::Records>>,
    fixed: usize,
    evidence_remaining: usize,
    pub evidence: Vec<(SourceSpan, Solution)>,
}

struct Frame {
    projection: usize,
    base: usize,
    pc: usize,
    id: usize,
    destination: usize,
    loops: usize,
    constant: bool,
}

struct Counter {
    pc: usize,
    i: i64,
}

fn get(reg: &[Option<V>], i: usize) -> Result<&V, Cause> {
    reg.get(i).and_then(Option::as_ref).ok_or(Cause::Invalid)
}

/// The nominal coordinate system is checked before execution. Store just
/// the displacement, charging for the actual vector length before allocation.
fn origin(t: &Type, work: &mut usize) -> Result<V, Cause> {
    use millrace_symbols::Domain;

    let Type::Point(point) = t else {
        return Err(Cause::Invalid);
    };

    let d = point.displacement.domain().ok_or(Cause::Invalid)?;

    let zero = match d {
        Domain::Int => Number::Int(0),
        Domain::Rational => Number::Ratio(0.into()),
        Domain::Real => Number::Real(0.0),
        _ => return Err(Cause::Invalid),
    };

    if let Type::Vector(_, axis, false) = &point.displacement {
        let n = axis.size().ok_or(Cause::Invalid)?;

        *work = work.checked_sub(n).ok_or(Cause::Limit)?;

        Ok(V::Array(Array::from_fn(Shape::Column(n), d, |_, _| Ok(zero))?))
    } else {
        Ok(V::Num(zero))
    }
}

fn conform(t: &Type, v: &V) -> Result<(), Cause> {
    let axis = |a: &Axis, n: usize| a.size().is_none_or(|m| m == n);

    let valid = match (t, v) {
        (Type::Nullable(_), V::Absent) => true,
        (Type::Nullable(inner), v) => return conform(inner, v),
        (Type::Point(point), _) => return conform(&point.displacement, v),
        (Type::Vector(_, a, r), V::Array(array)) => match array.shape() {
            Shape::Row(n) => *r && axis(a, n) && t.domain() == Some(array.domain()),
            Shape::Column(n) => !*r && axis(a, n) && t.domain() == Some(array.domain()),
            _ => false,
        },
        (Type::Matrix(_, a, b), V::Array(array)) => {
            matches!(
                array.shape(),
                Shape::Matrix(m, n) if axis(a, m) && axis(b, n) && t.domain() == Some(array.domain())
            )
        }
        (Type::Number(d, _), V::Num(n)) => *d == n.domain(),
        (t, V::Collection(c)) => {
            millrace_symbols::known::collection(t).is_some_and(|kind| kind.value.is_some() == c.map)
        }
        (Type::Bool, V::Bool(_))
        | (Type::Tuple(_), V::Record(_))
        | (Type::Model(..), V::Callable(_) | V::Bound(_))
        | (Type::Callable(..), V::Callable(_))
        | (Type::Sequence(_), V::List(_))
        | (Type::Nominal(..), V::Record(_)) => true,
        (Type::View(required), V::View(v)) => required.accepts(v.schema()),
        (Type::Enum(e), V::Variant(v)) => v.owner == e.identity && e.variants.get(&v.label) == Some(v),
        _ => false,
    };

    if valid {
        Ok(())
    } else {
        Err(Cause::Numeric(Fault::Shape))
    }
}

/// Raw inputs have no proof of nominal construction. Decode such inputs
/// through a typed constructor before allowing a field access.
fn external<'a>(plan: &ProcedurePlan, mut t: &'a Type, mut v: &'a V) -> Result<(), Cause> {
    // Keep only unfinished sibling ranges. Scalar inputs and singleton
    // chains take no allocation, and data nesting consumes no call frames.
    let mut pending = Vec::new();

    loop {
        conform(t, v)?;

        match (t, v) {
            (Type::Nullable(_), V::Absent) => {}
            (Type::Nullable(inner), _) => {
                t = inner;
                continue;
            }
            (Type::Sequence(item), V::List(values)) => {
                if let Some((first, rest)) = values.split_first() {
                    if !rest.is_empty() {
                        pending.push((item.as_ref(), rest));
                    }

                    t = item;
                    v = first;
                    continue;
                }
            }
            (Type::Model(..), _) | (_, V::Bound(_)) => return Err(Cause::Invalid),
            (Type::Callable(inputs, out), V::Callable(id)) => {
                let callee = plan.routines.get(*id).ok_or(Cause::Invalid)?;

                if !callee.callable || &callee.parameters != inputs || callee.result != **out {
                    return Err(Cause::Invalid);
                }
            }
            (_, V::View(v)) if !v.projections().is_empty() || v.cursor().is_some() => return Err(Cause::Invalid),
            (_, V::Record(_) | V::Collection(_)) => return Err(Cause::Invalid),
            (_, V::Num(Number::Real(x))) if !x.is_finite() => {
                return Err(Cause::Numeric(Fault::Domain));
            }
            (_, V::Num(Number::Complex(x, y))) if !x.is_finite() || !y.is_finite() => {
                return Err(Cause::Numeric(Fault::Domain));
            }
            _ => {}
        }

        let Some((item, rest)) = pending.pop() else {
            return Ok(());
        };

        t = item;
        v = &rest[0];

        if rest.len() > 1 {
            pending.push((item, &rest[1..]));
        }
    }
}

impl<'p> Machine<'p> {
    pub fn prepare(plan: &'p ProcedurePlan, limits: Limits) -> Option<Self> {
        Some(Image::prepare(plan, limits)?.worker())
    }

    fn reset(&mut self) {
        self.registers.clear();
        self.frames.clear();
        self.loops.clear();

        for index in self.touched.drain(..) {
            self.positions[index] = 0;
        }

        self.constants.truncate(self.fixed);

        if let Some(records) = &mut self.records {
            records.reset();
        }

        self.evidence.clear();
        self.evidence_remaining = self.limits.evidence_entries;
    }

    fn worker_for(code: Arc<Verified<'p>>, limits: Limits) -> Self {
        Self {
            positions: vec![0; code.code().routines.len()],
            code,
            limits,
            registers: Vec::new(),
            frames: Vec::new(),
            loops: Vec::new(),
            constants: Vec::new(),
            records: None,
            fixed: 0,
            touched: Vec::new(),
            evidence_remaining: limits.evidence_entries,
            evidence: Vec::new(),
        }
    }

    pub fn evaluate(&mut self, entry: usize, args: &[V]) -> Result<V, Failure> {
        self.evaluate_with_views(entry, args, None)
    }

    pub fn evaluate_with_views(
        &mut self,
        entry: usize,
        args: &[V],
        observations: Option<&mut dyn Observations>,
    ) -> Result<V, Failure> {
        let mut remaining = self.limits.work;

        self.evaluate_metered(entry, args, observations, &mut remaining)
    }

    /// Keep a caller-owned budget across independent activations, including
    /// rejected calls. Each activation retains the ordinary local ceiling.
    pub fn evaluate_metered(
        &mut self,
        entry: usize,
        args: &[V],
        observations: Option<&mut dyn Observations>,
        remaining: &mut usize,
    ) -> Result<V, Failure> {
        self.reset();

        let mut site = None;
        let start = (*remaining).min(self.limits.work);
        let mut work = start;
        let result = self.run(entry, args, &|_, _| None, &mut work, &mut site, observations);

        *remaining -= start - work;

        result.map_err(|cause| {
            self.evidence.clear();

            Failure { site, cause }
        })
    }

    /// Evaluate a sequence of selected definitions against a single immutable
    /// snapshot. Cache definitions only within this activation. A failure
    /// drops every provisional result, including solve evidence.
    pub fn activate(&mut self, entries: &[usize], ports: &[Option<V>]) -> Result<Vec<V>, Failure> {
        let mut values = Vec::with_capacity(entries.len());

        self.activate_into(entries, ports, &mut values)?;

        Ok(values)
    }

    pub fn activate_into(
        &mut self,
        entries: &[usize],
        ports: &[Option<V>],
        values: &mut Vec<V>,
    ) -> Result<(), Failure> {
        self.activate_with(entries, &|i, _| ports.get(i).cloned().flatten(), values)
    }

    pub fn activate_with(
        &mut self,
        entries: &[usize],
        ports: &dyn Fn(usize, Option<(i64, i64)>) -> Option<V>,
        values: &mut Vec<V>,
    ) -> Result<(), Failure> {
        self.reset();
        values.clear();

        let mut remaining = self.limits.work;

        for &id in entries {
            match self.demand(id, ports, &mut remaining) {
                Ok(v) => values.push(v),
                Err(failure) => {
                    values.clear();
                    self.reset();

                    return Err(failure);
                }
            }
        }

        Ok(())
    }

    pub(crate) fn begin_demands(&mut self) -> usize {
        self.reset();

        self.limits.work
    }

    pub(crate) fn demand(
        &mut self,
        id: usize,
        ports: &dyn Fn(usize, Option<(i64, i64)>) -> Option<V>,
        remaining: &mut usize,
    ) -> Result<V, Failure> {
        if let Some(&pos) = self.positions.get(id)
            && pos >= 2
        {
            return Ok(self.constants[pos - 2].clone());
        }

        let mut site = None;

        let v = self
            .run(id, &[], ports, remaining, &mut site, None)
            .map_err(|cause| Failure { site, cause })?;

        self.positions[id] = self.constants.len() + 2;
        self.touched.push(id);
        self.constants.push(v.clone());

        Ok(v)
    }

    /// Validate a closed batch with one cache. Each declaration owns its
    /// work and evidence budgets. The visitor sees only newly demanded solves.
    pub fn check_constants(
        &mut self,
        entries: impl IntoIterator<Item = usize>,
        mut report: impl FnMut(usize, &[(SourceSpan, Solution)]),
    ) -> Result<(), (usize, Failure)> {
        self.reset();

        for id in entries {
            self.evidence.clear();
            self.evidence_remaining = self.limits.evidence_entries;

            let cached = self.constants.len();
            let touched = self.touched.len();
            let mut work = self.limits.work;

            if let Err(failure) = self.demand(id, &|_, _| None, &mut work) {
                self.reset();

                return Err((id, failure));
            }

            if !self.evidence.is_empty() {
                report(id, &self.evidence);
            }

            // Replaying a charged call from a different root would otherwise
            // bypass its logical work and depth budgets. Retain pure data only.
            if work != self.limits.work {
                for i in self.touched.drain(touched..) {
                    self.positions[i] = 0;
                }

                self.constants.truncate(cached);
            }
        }

        Ok(())
    }

    fn run(
        &mut self,
        entry: usize,
        args: &[V],
        ports: &dyn Fn(usize, Option<(i64, i64)>) -> Option<V>,
        work: &mut usize,
        site: &mut Option<SourceSpan>,
        mut observations: Option<&mut dyn Observations>,
    ) -> Result<V, Cause> {
        let code = self.code.code();

        let charge = |w: &mut usize| -> Result<(), Cause> {
            *w = w.checked_sub(1).ok_or(Cause::Limit)?;

            Ok(())
        };

        let root = code.plan.routines.get(entry).ok_or(Cause::Invalid)?;
        let mut depth = usize::from(root.callable);

        if root.callable {
            charge(work)?;
        }

        if self.limits.depth == 0 || root.parameters.len() != args.len() {
            return Err(Cause::Invalid);
        }

        if root.slots.len() > self.limits.registers {
            return Err(Cause::Limit);
        }

        let evidence_remaining = &mut self.evidence_remaining;
        let mut buffers: Vec<materialize::Buffer> = Vec::new();

        self.registers.resize(root.slots.len(), None);

        for (i, v) in args.iter().enumerate() {
            external(code.plan, &root.slots[i], v)?;

            self.registers[i] = Some(v.clone())
        }

        self.frames.push(Frame {
            projection: 0,
            base: 0,
            pc: 0,
            id: entry,
            destination: 0,
            loops: 0,
            constant: false,
        });

        loop {
            let f = self.frames.last_mut().ok_or(Cause::Invalid)?;
            let procedure = &code.plan.routines[f.id];
            let pc = f.pc;

            f.pc += 1;

            let (at, step) = procedure.steps.get(pc).ok_or(Cause::Invalid)?;

            *site = Some(*at);

            let reg = &self.registers[f.base..];
            let read = |i: usize| get(reg, i);

            let yes = |i: u32| -> Result<bool, Cause> {
                if let V::Bool(v) = read(i as usize)? {
                    Ok(*v)
                } else {
                    Err(Cause::Invalid)
                }
            };

            match code.routines[f.id][pc] {
                I::Return(i) => {
                    let value = read(i as usize)?.clone();

                    conform(&procedure.result, &value)?;

                    let frame = self.frames.pop().unwrap();

                    self.loops.truncate(frame.loops);
                    self.registers.truncate(frame.base);

                    if self.frames.is_empty() {
                        return Ok(value);
                    }

                    if !frame.constant {
                        depth -= 1;
                    }

                    if frame.constant {
                        self.positions[frame.id] = self.constants.len() + 2;
                        self.constants.push(value.clone());
                    }

                    self.registers[frame.destination] = Some(value)
                }
                I::Unless(i, j) => {
                    if !yes(i)? {
                        f.pc = j as usize
                    }
                }
                I::While(i, j) => {
                    if yes(i)? {
                        charge(work)?;
                    } else {
                        f.pc = j as usize
                    }
                }
                I::Jump(j) => f.pc = j as usize,
                I::Leave(j, n) => {
                    let depth = self
                        .loops
                        .len()
                        .checked_sub(n as usize)
                        .filter(|&depth| depth >= f.loops)
                        .ok_or(Cause::Invalid)?;

                    self.loops.truncate(depth);
                    f.pc = j as usize;
                }
                I::Assert(i) => {
                    if !yes(i)? {
                        return Err(if matches!(step, Step::Assert(_, true)) {
                            Cause::Static
                        } else {
                            Cause::Contract
                        });
                    }
                }
                I::Iterate(slot, exit) => {
                    let Step::Iterate { source, end, inclusive, .. } = step else {
                        return Err(Cause::Invalid);
                    };

                    let seq = read(*source)?;

                    let (first, last) = if let Some(j) = end {
                        (int(seq)?, int(read(*j)?)?)
                    } else {
                        (0, length(seq)? as i64)
                    };

                    let current = if self.loops.len() > f.loops && self.loops.last().unwrap().pc == pc {
                        self.loops.last().unwrap().i
                    } else {
                        self.loops.push(Counter { pc, i: first });

                        first
                    };

                    if current > last || (current == last && !*inclusive) {
                        f.pc = exit as usize;
                        self.loops.pop();
                        continue;
                    }

                    charge(work)?;

                    let value = if end.is_some() {
                        V::Num(Number::Int(current))
                    } else {
                        item(seq, current as usize)?
                    };

                    self.registers[f.base + slot as usize] = Some(value)
                }
                I::Advance(to) => {
                    let counter = self.loops.last_mut().ok_or(Cause::Invalid)?;

                    if let Some(next) = counter.i.checked_add(1) {
                        counter.i = next;

                        f.pc = to as usize
                    } else {
                        self.loops.pop();
                    }
                }
                I::Invariant(i) if reg[i as usize].is_some() => continue,
                I::Invariant(i) | I::Eval(i) => {
                    let dst = f.base + i as usize;

                    let Step::Set(_, op) = step else {
                        return Err(Cause::Invalid);
                    };

                    let value = match op {
                        Op::Literal(v) => v.clone(),
                        Op::Origin => origin(&procedure.slots[i as usize], work)?,
                        Op::IntegerDraw { port, low, high } => {
                            let lo = int(read(*low)?)?;
                            let hi = int(read(*high)?)?;

                            if lo > hi {
                                return Err(Cause::Numeric(Fault::Domain));
                            }

                            let value = ports(*port, Some((lo, hi))).ok_or(Cause::MissingPort(*port))?;

                            if !(lo..=hi).contains(&int(&value)?) {
                                return Err(Cause::Numeric(Fault::Domain));
                            }

                            value
                        }
                        Op::Port(port) => {
                            let v = ports(*port, None).ok_or(Cause::MissingPort(*port))?;
                            let ty = code.plan.ports.get(*port).ok_or(Cause::Invalid)?;

                            external(code.plan, ty, &v)?;

                            v
                        }
                        Op::Present(i) => V::Bool(!matches!(read(*i)?, V::Absent)),
                        Op::Payload(i) => match read(*i)? {
                            V::Absent => return Err(Cause::Invalid),
                            v => v.clone(),
                        },
                        Op::Wrap(i) | Op::Copy(i) | Op::PerSecond(i) => read(*i)?.clone(),
                        Op::Apply(kind @ (B::Advance | B::NextVersion | B::ExactRow | B::Stamp), operands, _) => {
                            let V::View(view) = read(operands[0])? else {
                                return Err(Cause::Invalid);
                            };

                            charge(work)?;

                            if *kind != B::Stamp {
                                let request = match kind {
                                    B::Advance => Seek::Next,
                                    B::NextVersion => Seek::Version,
                                    B::ExactRow => {
                                        let V::Num(Number::Ratio(event)) = read(operands[1])? else {
                                            return Err(Cause::Invalid);
                                        };

                                        let sequence =
                                            u64::try_from(int(read(operands[2])?)?).map_err(|_| Cause::Contract)?;

                                        Seek::Exact { event: *event, sequence }
                                    }
                                    _ => unreachable!(),
                                };

                                let provider = observations.as_deref_mut().ok_or(Cause::Invalid)?;

                                if let Some(cursor) = provider.advance(view, request, work)? {
                                    conform(&view.original().payload, &cursor.payload)?;

                                    V::View(view.positioned(cursor).into())
                                } else {
                                    V::Absent
                                }
                            } else {
                                let row = view.cursor().ok_or(Cause::Invalid)?;
                                let sequence = i64::try_from(row.key.1).map_err(|_| Cause::Invalid)?;

                                V::Record(
                                    vec![
                                        V::Num(Number::Ratio(row.event)),
                                        V::Num(Number::Ratio(row.available)),
                                        V::Num(Number::Int(sequence)),
                                        V::Num(Number::Int(i64::from(row.revision))),
                                    ]
                                    .into(),
                                )
                            }
                        }
                        Op::Apply(B::Project, operands, _) => {
                            let (V::View(view), V::Callable(id), Type::View(schema)) =
                                (read(operands[0])?, read(operands[1])?, &procedure.slots[i as usize])
                            else {
                                return Err(Cause::Invalid);
                            };

                            let count = view.projections().len() + 1;

                            if count > self.limits.depth {
                                return Err(Cause::Limit);
                            }

                            *work = work.checked_sub(count).ok_or(Cause::Limit)?;

                            V::View(view.project(schema.clone(), *id).into())
                        }
                        Op::Interpret { model, targets } => {
                            let lookup = |id| {
                                targets
                                    .binary_search_by_key(&id, |p| p.0)
                                    .map(|i| targets[i].1)
                                    .map_err(|_| Cause::Invalid)
                            };

                            match read(*model)? {
                                V::Callable(id) => V::Callable(lookup(*id)?),
                                V::Bound(original) => {
                                    let mut selected = (**original).clone();

                                    selected.entry = lookup(original.entry)?;

                                    V::Bound(selected.into())
                                }
                                _ => return Err(Cause::Invalid),
                            }
                        }
                        Op::Bind { model, values } => {
                            use millrace_expression_ir::routine::BoundSelection;

                            let mut bound = match read(*model)? {
                                V::Callable(id) => {
                                    let arity = code.plan.routines.get(*id).ok_or(Cause::Invalid)?.parameters.len();

                                    BoundSelection { entry: *id, arguments: vec![None; arity].into() }
                                }
                                V::Bound(b) => (**b).clone(),
                                _ => return Err(Cause::Invalid),
                            };

                            let mut supplied = values.iter().peekable();

                            for (open, value) in bound.arguments.iter_mut().filter(|v| v.is_none()).enumerate() {
                                if let Some((_, slot)) = supplied.next_if(|(i, _)| *i == open) {
                                    *value = Some(read(*slot)?.clone());
                                }
                            }

                            if supplied.next().is_some() {
                                return Err(Cause::Invalid);
                            }

                            V::Bound(bound.into())
                        }
                        Op::Call { .. }
                        | Op::Constant(_)
                        | Op::Apply(B::Collect | B::Sort | B::Last | B::AsOf | B::Current, ..) => {
                            let mut input = None;
                            let mut bound = None;

                            let (id, params, constant) = match op {
                                Op::Call { callee, arguments } => match read(*callee)? {
                                    V::Callable(id) => (*id, arguments.as_ref(), false),
                                    V::Bound(b) if arguments.is_empty() => {
                                        bound = Some(b.clone());

                                        (b.entry, &[][..], false)
                                    }
                                    _ => return Err(Cause::Invalid),
                                },
                                Op::Apply(kind @ (B::Collect | B::Sort), operands, _) => {
                                    let V::Record(source) = read(operands[0])? else {
                                        return Err(Cause::Invalid);
                                    };

                                    let [initial, V::Callable(id)] = source.as_ref() else {
                                        return Err(Cause::Invalid);
                                    };

                                    // The stepping routine returns into the destination.
                                    // Re-enter this instruction until the first absent step.
                                    if let Some(active) = buffers.last_mut().filter(|b| b.destination == dst) {
                                        match read(i as usize)? {
                                            V::Absent => {
                                                let buffer = buffers.pop().ok_or(Cause::Invalid)?;

                                                self.registers[dst] = Some(buffer.finish(*kind == B::Sort, work)?);
                                                continue;
                                            }
                                            V::Record(step) => {
                                                let [state, item] = step.as_ref() else {
                                                    return Err(Cause::Invalid);
                                                };

                                                active.append(item, work)?;
                                                input = Some(state.clone());
                                            }
                                            _ => return Err(Cause::Invalid),
                                        }
                                    } else {
                                        buffers.push(materialize::Buffer::new(dst));
                                        input = Some(initial.clone());
                                    }

                                    f.pc = pc;

                                    (*id, &[][..], false)
                                }
                                Op::Apply(B::Last | B::AsOf | B::Current, operands, _) => {
                                    let V::View(view) = read(operands[0])? else {
                                        return Err(Cause::Invalid);
                                    };

                                    // Resume at this instruction after a projection. The
                                    // child writes the intermediate result into dst.
                                    let row = if f.projection == 0 && matches!(op, Op::Apply(B::Current, ..)) {
                                        view.cursor().ok_or(Cause::Invalid)?.payload.clone()
                                    } else if f.projection == 0 {
                                        let cutoff = match operands.get(1) {
                                            Some(&slot) => {
                                                let V::Num(Number::Ratio(q)) = read(slot)? else {
                                                    return Err(Cause::Invalid);
                                                };

                                                Some(*q)
                                            }
                                            None => None,
                                        };

                                        charge(work)?;

                                        let provider = observations.as_deref_mut().ok_or(Cause::Invalid)?;

                                        let Some(value) = provider.select(view, cutoff, work)? else {
                                            self.registers[dst] = Some(V::Absent);
                                            continue;
                                        };

                                        conform(&view.original().payload, &value)?;

                                        value
                                    } else {
                                        read(i as usize)?.clone()
                                    };

                                    if view.projections().is_empty() {
                                        self.registers[dst] = Some(row);
                                        continue;
                                    }

                                    input = Some(row);

                                    let id = *view.projections().get(f.projection).ok_or(Cause::Invalid)?;

                                    f.projection += 1;

                                    if f.projection == view.projections().len() {
                                        f.projection = 0;
                                    } else {
                                        f.pc = pc;
                                    }

                                    (id, &[][..], false)
                                }
                                Op::Constant(id) => {
                                    let pos = self.positions.get_mut(*id).ok_or(Cause::Invalid)?;

                                    match *pos {
                                        0 => {
                                            *pos = 1;
                                            self.touched.push(*id);
                                        }
                                        1 => return Err(Cause::ConstantCycle),
                                        k => {
                                            self.registers[dst] = Some(self.constants[k - 2].clone());
                                            continue;
                                        }
                                    }

                                    (*id, &[][..], true)
                                }
                                _ => unreachable!(),
                            };

                            let next = code.plan.routines.get(id).ok_or(Cause::Invalid)?;

                            if next.parameters.len()
                                != params.len()
                                    + usize::from(input.is_some())
                                    + bound.as_ref().map_or(0, |b| b.arguments.len())
                            {
                                return Err(Cause::Invalid);
                            }

                            let caller = f.base;

                            if constant == next.callable {
                                return Err(Cause::Invalid);
                            }

                            if next.callable {
                                if depth >= self.limits.depth {
                                    return Err(Cause::Limit);
                                }

                                depth += 1;
                                charge(work)?;
                            }

                            let base = self.registers.len();

                            if next.slots.len() > self.limits.registers - base {
                                return Err(Cause::Limit);
                            }

                            if let Some(b) = bound {
                                for (i, value) in b.arguments.iter().enumerate() {
                                    let v = value.as_ref().ok_or(Cause::Invalid)?;

                                    conform(&next.slots[i], v)?;
                                    self.registers.push(Some(v.clone()));
                                }
                            }

                            for (index, param) in params.iter().enumerate() {
                                let v = get(&self.registers[..base], caller + param)?;

                                conform(&next.slots[index], v)?;

                                self.registers.push(Some(v.clone()))
                            }

                            if let Some(value) = input {
                                conform(&next.slots[0], &value)?;
                                self.registers.push(Some(value));
                            }

                            self.registers.resize(base + next.slots.len(), None);

                            self.frames.push(Frame {
                                projection: 0,
                                base,
                                pc: 0,
                                id,
                                destination: dst,
                                loops: self.loops.len(),
                                constant,
                            });

                            continue;
                        }
                        Op::Record(slots) => {
                            if let Some(kind) = millrace_symbols::known::collection(&procedure.slots[i as usize]) {
                                if !slots.is_empty() {
                                    return Err(Cause::Invalid);
                                }

                                V::Collection(
                                    millrace_expression_ir::routine::Collection {
                                        map: kind.value.is_some(),
                                        ..Default::default()
                                    }
                                    .into(),
                                )
                            } else {
                                records::build(Some(self.records.get_or_insert_default()), slots, reg)?
                            }
                        }
                        Op::Sequence(slots) => {
                            let values = slots.iter().map(|&s| read(s).cloned()).collect::<Result<Vec<_>, _>>()?;

                            V::List(values.into())
                        }
                        Op::Array(shape, domain, slots) => {
                            let n = shape.extents().1;

                            V::Array(Array::from_fn(*shape, *domain, |i, j| {
                                number(read(*slots.get(i * n + j).ok_or(Fault::Index)?).map_err(|_| Fault::Index)?)
                            })?)
                        }
                        Op::Field(rec, index) => {
                            let V::Record(fields) = read(*rec)? else {
                                return Err(Cause::Invalid);
                            };

                            fields.get(*index).cloned().ok_or(Cause::Invalid)?
                        }
                        Op::Apply(B::Fourier, a, _) => crate::intrinsic::fourier(read(a[0])?, work)?,
                        Op::Apply(B::Collection(op), a, _) => {
                            let mut args = [&V::Absent; 3];

                            for (dst, slot) in args.iter_mut().zip(a) {
                                *dst = read(*slot)?;
                            }

                            collections::apply(*op, args, work)?
                        }
                        Op::Apply(op, a, d) => {
                            let mut operands = [&V::Bool(false); 3];

                            if a.len() > 3 {
                                return Err(Cause::Invalid);
                            }

                            for (dst, slot) in operands.iter_mut().zip(a) {
                                *dst = read(*slot)?
                            }

                            apply(*op, &operands[..a.len()], *d, self.limits.solve, |e| {
                                *evidence_remaining = evidence_remaining
                                    .checked_sub(1)
                                    .and_then(|n| n.checked_sub(e.residual_squared.len()))
                                    .and_then(|n| n.checked_sub(e.value.shape().count().ok()?))
                                    .ok_or(Fault::Limit)?;

                                self.evidence.push((*at, e));

                                Ok(())
                            })?
                        }
                    };

                    conform(&procedure.slots[i as usize], &value)?;
                    self.registers[dst] = Some(value);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Seek {
    Next,
    Version,
    Exact {
        event: millrace_numerics::Rational,
        sequence: u64,
    },
}

/// Trusted decoder for a pinned observation source. Implementations check
/// the original schema and source handle, enforce the decision boundary
/// and return only the selected typed payload. No IO in this call.
pub trait Observations {
    fn advance(
        &mut self,
        view: &View,
        request: Seek,
        work: &mut usize,
    ) -> Result<Option<millrace_expression_ir::routine::Cursor>, Cause>;

    fn select(
        &mut self,
        view: &View,
        cutoff: Option<millrace_numerics::Rational>,
        work: &mut usize,
    ) -> Result<Option<V>, Cause>;
}
