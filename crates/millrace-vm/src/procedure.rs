use crate::intrinsic::{apply, int, item, length, number};
use millrace_bytecode::procedure::Instruction as I;
use millrace_bytecode_emitter::procedure::emit_procedures;
use millrace_bytecode_verifier::procedure::{Verified, verify_procedures};
use millrace_execution_ir::procedure::{ProcedurePlan, Step};
use millrace_expression_ir::routine::{Data as V, Operation as Op};
use millrace_numerics::{Array, Fault, Number, Shape, Solution, SolveBudget};
use millrace_source::SourceSpan;
use millrace_symbols::{Axis, Type};
use std::collections::{BTreeMap, BTreeSet};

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
            depth: 256,
            work: 1_000_000,
            instructions: 1_000_000,
            solve: Default::default(),
            evidence_entries: 1_048_576,
            registers: 1_048_576,
        }
    }
}
pub struct Machine<'p> {
    code: Verified<'p>,
    limits: Limits,
    registers: Vec<Option<V>>,
    frames: Vec<Frame>,
    loops: Vec<Counter>,
    constants: BTreeMap<usize, V>,
    active: BTreeSet<usize>,
    pub evidence: Vec<(SourceSpan, Solution)>,
}
struct Frame {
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
fn conform(t: &Type, v: &V) -> Result<(), Cause> {
    let axis = |a: &Axis, n: usize| a.size().is_none_or(|m| m == n);
    let valid = match (t, v) {
        (Type::Vector(_, a, r), V::Array(array)) => match array.shape() {
            Shape::Row(n) => *r && axis(a, n) && t.domain() == Some(array.domain()),
            Shape::Column(n) => !*r && axis(a, n) && t.domain() == Some(array.domain()),
            _ => false,
        },
        (Type::Matrix(_, a, b), V::Array(array)) => {
            matches!(array.shape(),Shape::Matrix(m,n) if axis(a,m)&&axis(b,n)&&t.domain()==Some(array.domain()))
        }
        (Type::Number(d, _), V::Num(n)) => *d == n.domain(),
        (Type::Bool, V::Bool(_))
        | (Type::Callable(..), V::Callable(_))
        | (Type::Sequence(_), V::List(_))
        | (Type::Nominal(..), V::Record(_)) => true,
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
fn external(plan: &ProcedurePlan, t: &Type, v: &V, depth: usize) -> Result<(), Cause> {
    if depth == 0 {
        return Err(Cause::Limit);
    }
    conform(t, v)?;
    match (t, v) {
        (Type::Sequence(item), V::List(values)) => {
            for value in values.iter() {
                external(plan, item, value, depth - 1)?;
            }
        }
        (Type::Callable(inputs, out), V::Callable(id)) => {
            let callee = plan.routines.get(*id).ok_or(Cause::Invalid)?;
            if &callee.parameters != inputs || callee.result != **out {
                return Err(Cause::Invalid);
            }
        }
        (_, V::Record(_)) => return Err(Cause::Invalid),
        (_, V::Num(Number::Real(x))) if !x.is_finite() => {
            return Err(Cause::Numeric(Fault::Domain));
        }
        (_, V::Num(Number::Complex(x, y))) if !x.is_finite() || !y.is_finite() => {
            return Err(Cause::Numeric(Fault::Domain));
        }
        _ => {}
    }
    Ok(())
}
impl<'p> Machine<'p> {
    pub fn prepare(plan: &'p ProcedurePlan, limits: Limits) -> Option<Self> {
        let code = verify_procedures(emit_procedures(plan, limits.instructions)?)?;
        Some(Self {
            code,
            limits,
            registers: Vec::new(),
            frames: Vec::new(),
            loops: Vec::new(),
            constants: BTreeMap::new(),
            active: BTreeSet::new(),
            evidence: Vec::new(),
        })
    }
    pub fn evaluate(&mut self, entry: usize, args: &[V]) -> Result<V, Failure> {
        self.registers.clear();
        self.frames.clear();
        self.loops.clear();
        self.active.clear();
        self.constants.clear();
        self.evidence.clear();
        let mut site = None;
        self.run(entry, args, &mut site).map_err(|cause| {
            self.evidence.clear();
            Failure { site, cause }
        })
    }
    fn run(&mut self, entry: usize, args: &[V], site: &mut Option<SourceSpan>) -> Result<V, Cause> {
        let code = self.code.code();
        let mut work = self.limits.work;
        let charge = |w: &mut usize| -> Result<(), Cause> {
            *w = w.checked_sub(1).ok_or(Cause::Limit)?;
            Ok(())
        };
        charge(&mut work)?;
        let root = code.plan.routines.get(entry).ok_or(Cause::Invalid)?;
        if self.limits.depth == 0 || root.parameters.len() != args.len() {
            return Err(Cause::Invalid);
        }
        if root.slots.len() > self.limits.registers {
            return Err(Cause::Limit);
        }
        let mut evidence_remaining = self.limits.evidence_entries;
        self.registers.resize(root.slots.len(), None);
        for (i, v) in args.iter().enumerate() {
            external(code.plan, &root.slots[i], v, self.limits.depth.min(128))?;
            self.registers[i] = Some(v.clone())
        }
        self.frames.push(Frame {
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
                    if frame.constant {
                        self.active.remove(&frame.id);
                        self.constants.insert(frame.id, value.clone());
                    }
                    self.registers[frame.destination] = Some(value)
                }
                I::Unless(i, j) => {
                    if !yes(i)? {
                        f.pc = j as usize
                    }
                }
                I::Jump(j) => f.pc = j as usize,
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
                    let Step::Iterate {
                        source,
                        end,
                        inclusive,
                        ..
                    } = step
                    else {
                        return Err(Cause::Invalid);
                    };
                    let seq = read(*source)?;
                    let (first, last) = if let Some(j) = end {
                        (int(seq)?, int(read(*j)?)?)
                    } else {
                        (0, length(seq)? as i64)
                    };
                    let current =
                        if self.loops.len() > f.loops && self.loops.last().unwrap().pc == pc {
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
                    charge(&mut work)?;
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
                I::Eval(i) => {
                    let dst = f.base + i as usize;
                    let Step::Set(_, op) = step else {
                        return Err(Cause::Invalid);
                    };
                    let value = match op {
                        Op::Literal(v) => v.clone(),
                        Op::Copy(i) => read(*i)?.clone(),
                        Op::Call { .. } | Op::Constant(_) => {
                            let (id, params, constant) = match op {
                                Op::Call { callee, arguments } => {
                                    let V::Callable(id) = read(*callee)? else {
                                        return Err(Cause::Invalid);
                                    };
                                    (*id, arguments.as_ref(), false)
                                }
                                Op::Constant(id) => {
                                    if let Some(cached) = self.constants.get(id) {
                                        self.registers[dst] = Some(cached.clone());
                                        continue;
                                    }
                                    if !self.active.insert(*id) {
                                        return Err(Cause::ConstantCycle);
                                    }
                                    (*id, &[][..], true)
                                }
                                _ => unreachable!(),
                            };
                            let next = code.plan.routines.get(id).ok_or(Cause::Invalid)?;
                            if next.parameters.len() != params.len() {
                                return Err(Cause::Invalid);
                            }
                            let caller = f.base;
                            if self.frames.len() >= self.limits.depth {
                                return Err(Cause::Limit);
                            }
                            charge(&mut work)?;
                            let base = self.registers.len();
                            if next.slots.len() > self.limits.registers - base {
                                return Err(Cause::Limit);
                            }
                            for (index, param) in params.iter().enumerate() {
                                let v = get(&self.registers[..base], caller + param)?;
                                conform(&next.slots[index], v)?;
                                self.registers.push(Some(v.clone()))
                            }
                            self.registers.resize(base + next.slots.len(), None);
                            self.frames.push(Frame {
                                base,
                                pc: 0,
                                id,
                                destination: dst,
                                loops: self.loops.len(),
                                constant,
                            });
                            continue;
                        }
                        Op::Sequence(slots) | Op::Record(slots) => {
                            let values = slots.iter().map(|&s| read(s).cloned()).collect::<Result<
                                Vec<_>,
                                _,
                            >>(
                            )?;
                            if matches!(op, Op::Record(_)) {
                                V::Record(values.into())
                            } else {
                                V::List(values.into())
                            }
                        }
                        Op::Array(shape, domain, slots) => {
                            let n = shape.extents().1;
                            V::Array(Array::from_fn(*shape, *domain, |i, j| {
                                number(
                                    read(*slots.get(i * n + j).ok_or(Fault::Index)?)
                                        .map_err(|_| Fault::Index)?,
                                )
                            })?)
                        }
                        Op::Field(rec, index) => {
                            let V::Record(fields) = read(*rec)? else {
                                return Err(Cause::Invalid);
                            };
                            fields.get(*index).cloned().ok_or(Cause::Invalid)?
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
                                evidence_remaining = evidence_remaining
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
