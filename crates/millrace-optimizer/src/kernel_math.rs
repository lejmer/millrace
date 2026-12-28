//! Inline the straight-line real subset, preserving every check in
//! evaluation order. Reject data-dependent control flow before execution.
use millrace_execution_ir::{
    kernel_math::{Kernel, Node, Op, Problem},
    procedure::{ProcedurePlan, Step},
};
use millrace_expression_ir::routine::{Builtin as B, Data, Operation};
use millrace_numerics::Number;
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Type};

#[derive(Clone, Copy)]
enum Binding {
    Value(usize),
    Function(usize),
    Integer(i64),
}

struct Builder<'a> {
    plan: &'a ProcedurePlan,
    inputs: usize,
    nodes: Vec<Node>,
    remaining: usize,
}

pub fn specialize(plan: &ProcedurePlan, entry: usize) -> Result<Kernel, Problem> {
    let f = plan.routines.get(entry).ok_or(Problem::Shape)?;
    let inputs = f.parameters.len();

    if inputs > 64
        || f.result != Type::number(Domain::Real)
        || f.parameters.iter().any(|(_, ty, _)| *ty != Type::number(Domain::Real))
    {
        return Err(Problem::Unsupported(f.steps.first().map(|s| s.0)));
    }

    let mut builder = Builder { plan, inputs, nodes: vec![], remaining: 262144 };
    let args = (0..inputs).map(Binding::Value).collect::<Vec<_>>();

    let Binding::Value(output) = builder.inline(entry, &args, 0)? else {
        return Err(Problem::Shape);
    };

    Kernel::checked(inputs, builder.nodes, output)
}

impl Builder<'_> {
    fn push(&mut self, site: SourceSpan, op: Op, a: usize, b: usize) -> Result<Binding, Problem> {
        if self.nodes.len() >= 65536 {
            return Err(Problem::Limit);
        }

        let index = self.inputs + self.nodes.len();

        self.nodes.push(Node { op, a, b, site });

        Ok(Binding::Value(index))
    }

    fn inline(&mut self, entry: usize, args: &[Binding], depth: usize) -> Result<Binding, Problem> {
        let f = self.plan.routines.get(entry).ok_or(Problem::Shape)?;

        if depth >= 48
            || f.slots.len() > self.remaining
            || args.len() != f.parameters.len()
            || args.len() > f.slots.len()
        {
            return Err(Problem::Limit);
        }

        self.remaining -= f.slots.len();

        let mut slots = vec![None; f.slots.len()];

        for (slot, arg) in slots.iter_mut().zip(args) {
            *slot = Some(*arg)
        }

        for &(site, ref step) in &f.steps {
            self.remaining = self.remaining.checked_sub(1).ok_or(Problem::Limit)?;

            let unsupported = Problem::Unsupported(Some(site));
            let read = |i: usize| slots.get(i).copied().flatten().ok_or(unsupported);

            let value = |i| match read(i)? {
                Binding::Value(v) => Ok(v),
                _ => Err(unsupported),
            };

            let (dst, expr) = match step {
                Step::Return(i) => return read(*i),
                Step::Assert(i, _) => {
                    let x = value(*i)?;

                    self.push(site, Op::Assert, x, x)?;
                    continue;
                }
                Step::Set(i, expr) => (*i, expr),
                _ => return Err(unsupported),
            };

            let result = match expr {
                Operation::Literal(Data::Num(Number::Real(x))) => self.push(site, Op::Constant(*x), 0, 0)?,
                Operation::Literal(Data::Num(Number::Int(n))) => Binding::Integer(*n),
                Operation::Literal(Data::Callable(id)) => Binding::Function(*id),
                Operation::Copy(i) => read(*i)?,
                Operation::Constant(id) => self.inline(*id, &[], depth + 1)?,
                Operation::Call { callee, arguments } => {
                    let Binding::Function(id) = read(*callee)? else {
                        return Err(unsupported);
                    };

                    let actual = arguments.iter().map(|&i| read(i)).collect::<Result<Vec<_>, _>>()?;

                    self.inline(id, &actual, depth + 1)?
                }
                Operation::Apply(B::Pow, ids, _) if ids.len() == 2 => {
                    let Binding::Integer(n) = read(ids[1])? else {
                        return Err(unsupported);
                    };

                    self.power(site, value(ids[0])?, n)?
                }
                Operation::Apply(b, ids, _) if ids.len() == b.arity() && ids.len() <= 2 => {
                    let op = match b {
                        B::Add => Op::Add,
                        B::Sub => Op::Sub,
                        B::Mul => Op::Mul,
                        B::Div => Op::Div,
                        B::Neg => Op::Neg,
                        B::Min => Op::Min,
                        B::Max => Op::Max,
                        B::Sqrt => Op::Sqrt,
                        B::Cos => Op::Cos,
                        B::Ln => Op::Ln,
                        B::Exp => Op::Exp,
                        B::Erfc => Op::Erfc,
                        B::Lt => Op::Lt,
                        B::Le => Op::Le,
                        B::Gt => Op::Gt,
                        B::Ge => Op::Ge,
                        B::Eq => Op::Eq,
                        B::Ne => Op::Ne,
                        _ => return Err(unsupported),
                    };

                    self.push(site, op, value(ids[0])?, value(*ids.last().unwrap())?)?
                }
                _ => return Err(unsupported),
            };

            *slots.get_mut(dst).ok_or(Problem::Shape)? = Some(result);
        }

        Err(Problem::Shape)
    }

    // Mirror Number::pow_integer, including the reciprocal before squaring.
    fn power(&mut self, site: SourceSpan, mut x: usize, n: i64) -> Result<Binding, Problem> {
        if n <= 0 {
            let one = self.push(site, Op::Constant(1.), 0, 0)?;

            if n == 0 {
                return Ok(one);
            }

            self.push(site, Op::Div, self.inputs + self.nodes.len() - 1, x)?;
            x = self.inputs + self.nodes.len() - 1;
        }

        let k = n.unsigned_abs();
        let mut product = x;

        for bit in (0..63 - k.leading_zeros()).rev() {
            self.push(site, Op::Mul, product, product)?;
            product = self.inputs + self.nodes.len() - 1;

            if k >> bit & 1 == 1 {
                self.push(site, Op::Mul, product, x)?;
                product = self.inputs + self.nodes.len() - 1;
            }
        }

        Ok(Binding::Value(product))
    }
}
