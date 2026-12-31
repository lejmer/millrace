//! Prove failures in the deterministic prefix of a demanded sampler.
//! Unavailable ports stay unknown. Never invent a representative innovation
//! or evaluate both branches of a guard. The VM still checks every live call.
use super::{Action, Data, Number, Operation, Routines, SourceSpan, Statement};
use millrace_diagnostics::{Issue, IssueKind};
use millrace_expression_ir::routine::Builtin;

#[derive(Clone, Copy)]
enum Value {
    Number(Number),
    Bool(bool),
    Function(usize),
}

#[derive(Clone, Copy)]
struct Fact {
    value: Value,
    origin: Option<SourceSpan>,
}

impl Fact {
    fn new(data: &Data, origin: Option<SourceSpan>) -> Option<Self> {
        let value = match data {
            Data::Num(n) => Value::Number(*n),
            Data::Bool(b) => Value::Bool(*b),
            Data::Callable(i) => Value::Function(*i),
            _ => return None,
        };

        Some(Self { value, origin })
    }

    fn number(self) -> Option<Number> {
        match self.value {
            Value::Number(n) => Some(n),
            _ => None,
        }
    }
}

fn apply(op: Builtin, args: &[usize], slots: &[Option<Fact>], site: Option<SourceSpan>) -> Option<Fact> {
    let first = slots[*args.first()?]?;

    if op == Builtin::Neg {
        return Some(Fact {
            value: Value::Number(first.number()?.negated().ok()?),
            origin: site.or(first.origin),
        });
    }

    let second = slots[*args.get(1)?]?;
    let order = first.number()?.compare(second.number()?).ok()?;

    let value = match op {
        Builtin::Lt => order.is_lt(),
        Builtin::Le => order.is_le(),
        Builtin::Ge => order.is_ge(),
        Builtin::Gt => order.is_gt(),
        Builtin::Eq => order.is_eq(),
        Builtin::Ne => order.is_ne(),
        _ => return None,
    };

    Some(Fact {
        value: Value::Bool(value),
        origin: second.origin.or(first.origin),
    })
}

struct Probe<'a> {
    ir: &'a Routines,
    ports: &'a [Option<Data>],
    active: std::collections::BTreeSet<usize>,
}

impl Probe<'_> {
    fn call(&mut self, entry: usize, args: &[Option<Fact>], depth: usize) -> Result<Option<Fact>, Issue> {
        let Some(routine) = self.ir.entries.get(entry) else {
            return Ok(None);
        };

        if args.len() != routine.parameters.len() || !self.active.insert(entry) {
            return Ok(None);
        }

        // Recursive edges need the live VM check. A long acyclic prefix
        // is still decidable, regardless of the number of slots visited.
        let result = millrace_base::on_stack(|| self.evaluate(entry, args, depth));

        self.active.remove(&entry);

        result
    }

    fn evaluate(&mut self, entry: usize, args: &[Option<Fact>], depth: usize) -> Result<Option<Fact>, Issue> {
        let routine = &self.ir.entries[entry];

        let mut slots = vec![None; routine.slots.len()];

        slots[..args.len()].copy_from_slice(args);

        let mut pending = vec![routine.body.iter()];

        while let Some(block) = pending.last_mut() {
            let Some(Statement { site, action }) = block.next() else {
                pending.pop();
                continue;
            };

            let origin = (depth == 0).then_some(*site);

            match action {
                Action::Set(dst, op) => {
                    slots[*dst] = match op {
                        Operation::Literal(value) => Fact::new(value, origin),
                        Operation::Copy(i) => slots[*i],
                        Operation::Port(i) => {
                            self.ports.get(*i).and_then(Option::as_ref).and_then(|v| Fact::new(v, origin))
                        }
                        Operation::Constant(i) => self.call(*i, &[], depth + 1)?.map(|mut f| {
                            f.origin = origin.or(f.origin);

                            f
                        }),
                        Operation::IntegerDraw { low, high, .. } => {
                            if let (Some(a), Some(b)) = (slots[*low], slots[*high])
                                && let (Some(Number::Int(lo)), Some(Number::Int(hi))) = (a.number(), b.number())
                                && lo > hi
                            {
                                return Err(Issue::new(b.origin.unwrap_or(*site), IssueKind::Domain)
                                    .with_related(a.origin.unwrap_or(*site)));
                            }

                            None
                        }
                        Operation::Apply(op, args, _) => apply(*op, args, &slots, origin),
                        Operation::Call { callee, arguments } => {
                            let Some(Value::Function(id)) = slots[*callee].map(|f| f.value) else {
                                return Ok(None);
                            };

                            let args = arguments.iter().map(|&i| slots[i]).collect::<Vec<_>>();

                            self.call(id, &args, depth + 1)?
                        }
                        _ => None,
                    };
                }
                Action::If { test, yes, no } => {
                    let Some(Value::Bool(take)) = slots[*test].map(|f| f.value) else {
                        return Ok(None);
                    };

                    pending.push(if take {
                        yes.iter()
                    } else {
                        no.iter()
                    });
                }
                Action::Assert(i, _) => {
                    if let Some(Fact { value: Value::Bool(false), origin: Some(at) }) = slots[*i] {
                        return Err(Issue::new(at, IssueKind::Domain).with_related(*site));
                    }
                }
                Action::Return(i) => return Ok(slots[*i]),
                _ => return Ok(None),
            }
        }

        Ok(None)
    }
}

pub fn check_arguments(ir: &Routines, entry: usize, ports: &[Option<Data>]) -> Result<(), Issue> {
    Probe { ir, ports, active: Default::default() }.call(entry, &[], 0).map(|_| ())
}
