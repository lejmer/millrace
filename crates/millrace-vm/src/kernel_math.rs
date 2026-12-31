//! Worker-local, bit-sensitive rebinding with forward and reverse products.
mod enclosure;

pub use enclosure::{Enclosure, Enclosures};
use millrace_execution_ir::kernel_math::{Kernel, Op, Problem};
use std::f64::consts::FRAC_2_SQRT_PI;

pub struct Evaluator<'a> {
    plan: &'a Kernel,
    primal: Vec<f64>,
    derivative: Vec<f64>,
    valid: bool,
    work: usize,
}

impl<'a> Evaluator<'a> {
    pub fn new(plan: &'a Kernel) -> Self {
        let n = plan.dependencies().len();

        Self {
            plan,
            primal: vec![0.; n],
            derivative: vec![0.; n],
            valid: false,
            work: 0,
        }
    }

    pub fn work(&self) -> usize {
        self.work
    }

    pub fn value(&mut self, inputs: &[f64]) -> Result<f64, Problem> {
        let plan = self.plan;

        if inputs.len() != plan.inputs() || inputs.iter().any(|x| !x.is_finite()) {
            return Err(Problem::Shape);
        }

        let mut changed = 0;

        for (i, &x) in inputs.iter().enumerate() {
            if self.primal[i].to_bits() != x.to_bits() {
                changed |= 1u64 << i;
                self.primal[i] = x;
            }
        }

        self.work = 0;

        let reuse = std::mem::take(&mut self.valid);

        if !reuse || changed != 0 {
            for (index, node) in plan.nodes().iter().enumerate() {
                let dst = inputs.len() + index;

                if reuse && plan.dependencies()[dst] & changed == 0 {
                    continue;
                }

                self.work += 1;

                execute(plan, &mut self.primal, *node, dst)?;
            }
        }

        self.valid = true;

        Ok(self.primal[plan.output()])
    }

    fn partials(&self, i: usize) -> Result<(f64, f64), Problem> {
        use Op::*;

        let node = self.plan.nodes()[i];

        if self.plan.guard(i).is_some_and(|g| self.primal[g] == 0.) {
            return Ok((0., 0.));
        }

        let x = self.primal[node.a];
        let y = self.primal[node.b];
        let z = self.primal[self.plan.inputs() + i];

        let pair = match node.op {
            Add => (1., 1.),
            Sub => (1., -1.),
            Mul => (y, x),
            Div => (1. / y, -z / y),
            Neg => (-1., 0.),
            Exp => (z, 0.),
            Ln => (1. / x, 0.),
            Cos => (-x.sin(), 0.),
            Sin => (x.cos(), 0.),
            Sqrt if z > 0. => (0.5 / z, 0.),
            Erfc => (-FRAC_2_SQRT_PI * (-x * x).exp(), 0.),
            Min | Max if x != y => {
                if z == x {
                    (1., 0.)
                } else {
                    (0., 1.)
                }
            }
            Min | Max | Sqrt | Indicator => return Err(Problem::Nondifferentiable(node.site)),
            // Comparisons feed contracts or explicit indicators.
            Constant(_) | Lt | Le | Gt | Ge | Eq | Ne | Assert | Gate(_) | Join(_) => (0., 0.),
        };

        Ok(pair)
    }

    pub fn jvp(&mut self, inputs: &[f64], direction: &[f64]) -> Result<(f64, f64), Problem> {
        let value = self.value(inputs)?;

        if direction.len() != inputs.len() || direction.iter().any(|x| !x.is_finite()) {
            return Err(Problem::Shape);
        }

        self.derivative[..inputs.len()].copy_from_slice(direction);

        let mut active = 0u64;

        for (i, &d) in direction.iter().enumerate() {
            if d != 0. {
                active |= 1 << i
            }
        }

        for (i, node) in self.plan.nodes().iter().enumerate() {
            let dst = inputs.len() + i;

            if self.plan.dependencies()[dst] & active == 0 {
                self.derivative[dst] = 0.;
                continue;
            }

            let (a, b) = self.partials(i)?;

            let d = a * self.derivative[node.a] + b * self.derivative[node.b];

            if !d.is_finite() {
                return Err(Problem::Domain(node.site));
            }

            self.derivative[dst] = d;
        }

        Ok((value, self.derivative[self.plan.output()]))
    }

    /// Differentiate with respect to the leading arguments. The rest are fixed.
    pub fn vjp(&mut self, inputs: &[f64], seed: f64, out: &mut [f64]) -> Result<f64, Problem> {
        let value = self.value(inputs)?;

        if out.len() > inputs.len() || !seed.is_finite() {
            return Err(Problem::Shape);
        }

        let active = if out.len() == 64 {
            u64::MAX
        } else {
            (1u64 << out.len()) - 1
        };

        self.derivative.fill(0.);
        self.derivative[self.plan.output()] = seed;

        for (i, node) in self.plan.nodes().iter().enumerate().rev() {
            let dst = inputs.len() + i;

            if self.plan.dependencies()[dst] & active == 0 {
                continue;
            }

            let d = self.derivative[dst];

            let (a, b) = self.partials(i)?;

            for (src, w) in [(node.a, a), (node.b, b)] {
                if self.plan.dependencies()[src] & active != 0 {
                    self.derivative[src] += w * d;

                    if !self.derivative[src].is_finite() {
                        return Err(Problem::Domain(node.site));
                    }
                }
            }
        }

        out.copy_from_slice(&self.derivative[..out.len()]);

        Ok(value)
    }

    /// Reverse a scalar recurrence f(state, parameter, fixed innovation).
    /// Scratch holds one state per block and one block of replayed states.
    pub fn recurrence(
        &mut self,
        initial: f64,
        parameter: f64,
        innovations: &[f64],
        block: usize,
        scratch: &mut [f64],
    ) -> Result<(f64, f64), Problem> {
        if block == 0 || innovations.is_empty() || block > innovations.len() {
            return Err(Problem::Shape);
        }

        let count = innovations.len().div_ceil(block);

        if scratch.len() < count + block {
            return Err(Problem::Limit);
        }

        let (anchors, states) = scratch.split_at_mut(count);

        let mut terminal = initial;

        for (anchor, chunk) in anchors.iter_mut().zip(innovations.chunks(block)) {
            *anchor = terminal;

            for &z in chunk {
                terminal = self.value(&[terminal, parameter, z])?
            }
        }

        let (mut seed, mut gradient) = (1., 0.);

        for (&anchor, chunk) in anchors.iter().zip(innovations.chunks(block)).rev() {
            let mut state = anchor;

            for (dst, &z) in states.iter_mut().zip(chunk) {
                *dst = state;
                state = self.value(&[state, parameter, z])?;
            }

            for (&x, &z) in states.iter().zip(chunk).rev() {
                let mut g = [0.; 2];

                self.vjp(&[x, parameter, z], seed, &mut g)?;
                seed = g[0];
                gradient += g[1];

                if !gradient.is_finite() {
                    return Err(Problem::Shape);
                }
            }
        }

        Ok((terminal, gradient))
    }
}

#[inline]
fn execute(
    plan: &Kernel,
    primal: &mut [f64],
    node: millrace_execution_ir::kernel_math::Node,
    dst: usize,
) -> Result<(), Problem> {
    if plan.guard(dst - plan.inputs()).is_some_and(|g| primal[g] == 0.) {
        primal[dst] = 0.;

        return Ok(());
    }

    let x = primal[node.a];
    let y = primal[node.b];

    use Op::*;

    let z = match node.op {
        Constant(v) => v,
        Add => x + y,
        Sub => x - y,
        Mul => x * y,
        Div => x / y,
        Neg => -x,
        Exp => x.exp(),
        Ln => x.ln(),
        Cos => x.cos(),
        Sin => x.sin(),
        Sqrt => x.sqrt(),
        Erfc => millrace_numerics::erfc(x),
        Min => {
            if x > y {
                y
            } else {
                x
            }
        }
        Max => {
            if x < y {
                y
            } else {
                x
            }
        }
        Lt => f64::from(x < y),
        Le => f64::from(x <= y),
        Gt => f64::from(x > y),
        Ge => f64::from(x >= y),
        Eq => f64::from(x == y),
        Ne => f64::from(x != y),
        Indicator => x,
        Gate(positive) => f64::from((x == 1.) == positive),
        Join(positive) => {
            if x == 1. {
                y
            } else {
                f64::from(!positive)
            }
        }
        Assert => {
            if x == 1. {
                1.
            } else {
                return Err(Problem::Contract(node.site));
            }
        }
    };

    if !z.is_finite() {
        return Err(Problem::Domain(node.site));
    }

    primal[dst] = z;

    Ok(())
}

/// Evaluate a fixed prefix with a small varying suffix. The first
/// successful call checks all nodes in source order. Afterwards only
/// nodes depending on the suffix need to be visited.
pub struct Repeated<'a> {
    plan: &'a Kernel,
    primal: Vec<f64>,
    schedule: Vec<u16>,
    fixed: usize,
    valid: bool,
    bound: bool,
}

impl<'a> Repeated<'a> {
    pub fn new(plan: &'a Kernel, varying: usize) -> Result<Self, Problem> {
        let fixed = plan.inputs().checked_sub(varying).ok_or(Problem::Shape)?;
        let mask = u64::MAX.checked_shl(fixed as u32).unwrap_or(0);
        let dynamic = &plan.dependencies()[plan.inputs()..];
        let mut schedule = Vec::with_capacity(dynamic.iter().filter(|&&m| m & mask != 0).count());

        for (i, &m) in dynamic.iter().enumerate() {
            if m & mask != 0 {
                schedule.push(i as u16)
            }
        }

        Ok(Self {
            plan,
            primal: vec![0.; plan.dependencies().len()],
            schedule,
            fixed,
            valid: false,
            bound: false,
        })
    }

    pub fn bind(&mut self, prefix: &[f64]) -> Result<(), Problem> {
        self.valid = false;
        self.bound = false;

        if prefix.len() != self.fixed || prefix.iter().any(|x| !x.is_finite()) {
            return Err(Problem::Shape);
        }

        self.primal[..self.fixed].copy_from_slice(prefix);
        self.bound = true;

        Ok(())
    }

    pub fn value(&mut self, suffix: &[f64]) -> Result<f64, Problem> {
        let inputs = self.plan.inputs();

        if !self.bound || suffix.len() != inputs - self.fixed || suffix.iter().any(|x| !x.is_finite()) {
            return Err(Problem::Shape);
        }

        self.primal[self.fixed..inputs].copy_from_slice(suffix);

        if self.valid {
            for &i in &self.schedule {
                let i = i as usize;

                execute(self.plan, &mut self.primal, self.plan.nodes()[i], inputs + i)?;
            }
        } else {
            for (i, &node) in self.plan.nodes().iter().enumerate() {
                execute(self.plan, &mut self.primal, node, inputs + i)?;
            }

            self.valid = true;
        }

        Ok(self.primal[self.plan.output()])
    }
}
