//! Optional deterministic error propagation over checked scalar kernels.
//! The hot point evaluator does not allocate or update this workspace.
use super::{Kernel, Op, Problem};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enclosure {
    pub lower: f64,
    pub upper: f64,
}

impl Enclosure {
    pub fn point(value: f64) -> Self {
        Self { lower: value, upper: value }
    }

    fn valid(self) -> bool {
        self.lower.is_finite() && self.upper.is_finite() && self.lower <= self.upper
    }

    fn outward(lower: f64, upper: f64) -> Self {
        Self { lower: lower.next_down(), upper: upper.next_up() }
    }

    fn corners(self, other: Self, op: fn(f64, f64) -> f64) -> Self {
        let values = [
            op(self.lower, other.lower),
            op(self.lower, other.upper),
            op(self.upper, other.lower),
            op(self.upper, other.upper),
        ];

        Self::outward(
            values.into_iter().fold(f64::INFINITY, f64::min),
            values.into_iter().fold(f64::NEG_INFINITY, f64::max),
        )
    }

    fn predicate(always: bool, possible: bool) -> Self {
        Self {
            lower: f64::from(always),
            upper: f64::from(possible),
        }
    }
}

pub struct Enclosures<'a> {
    plan: &'a Kernel,
    slots: Vec<Enclosure>,
}

impl<'a> Enclosures<'a> {
    pub fn new(plan: &'a Kernel) -> Self {
        Self {
            plan,
            slots: vec![Enclosure::point(0.); plan.dependencies().len()],
        }
    }

    pub fn evaluate(&mut self, inputs: &[Enclosure]) -> Result<Enclosure, Problem> {
        use Op::*;

        if inputs.len() != self.plan.inputs() || inputs.iter().any(|x| !x.valid()) {
            return Err(Problem::Shape);
        }

        self.slots[..inputs.len()].copy_from_slice(inputs);

        for (i, node) in self.plan.nodes().iter().enumerate() {
            let dst = inputs.len() + i;

            if self.plan.guard(i).is_some_and(|g| self.slots[g].upper == 0.) {
                self.slots[dst] = Enclosure::point(0.);
                continue;
            }

            let x = self.slots[node.a];
            let y = self.slots[node.b];
            let same = node.a == node.b;
            let equal = same || x == y && x.lower == x.upper;
            let disjoint = x.upper < y.lower || y.upper < x.lower;
            let unresolved = Problem::Unsupported(Some(node.site));

            let result = match node.op {
                Constant(value) => Enclosure::point(value),
                Add => Enclosure::outward(x.lower + y.lower, x.upper + y.upper),
                Sub if same => Enclosure::point(0.),
                Sub => Enclosure::outward(x.lower - y.upper, x.upper - y.lower),
                Mul => x.corners(y, |a, b| a * b),
                Div if y.lower <= 0. && y.upper >= 0. => return Err(Problem::Domain(node.site)),
                Div if same => Enclosure::point(1.),
                Div => x.corners(y, |a, b| a / b),
                Neg => Enclosure { lower: -x.upper, upper: -x.lower },
                Sqrt if x.lower < 0. => return Err(Problem::Domain(node.site)),
                Sqrt => Enclosure {
                    lower: x.lower.sqrt().next_down().max(0.),
                    upper: x.upper.sqrt().next_up(),
                },
                Min => Enclosure {
                    lower: x.lower.min(y.lower),
                    upper: x.upper.min(y.upper),
                },
                Max => Enclosure {
                    lower: x.lower.max(y.lower),
                    upper: x.upper.max(y.upper),
                },
                Lt => Enclosure::predicate(x.upper < y.lower, !same && x.lower < y.upper),
                Le => Enclosure::predicate(same || x.upper <= y.lower, x.lower <= y.upper),
                Gt => Enclosure::predicate(x.lower > y.upper, !same && x.upper > y.lower),
                Ge => Enclosure::predicate(same || x.lower >= y.upper, x.upper >= y.lower),
                Eq => Enclosure::predicate(equal, !disjoint),
                Ne => Enclosure::predicate(disjoint, !equal),
                Indicator => x,
                Gate(_) if x.lower != x.upper => return Err(unresolved),
                Gate(positive) => Enclosure::point(f64::from((x.lower == 1.) == positive)),
                Join(_) if x.lower == 1. => y,
                Join(positive) => Enclosure::point(f64::from(!positive)),
                Assert if x.upper == 0. => return Err(Problem::Contract(node.site)),
                Assert if x.lower == 1. => x,
                // No portable rounding guarantee for library transcendentals.
                Assert | Exp | Ln | Cos | Sin | Erfc => return Err(unresolved),
            };

            if !result.valid() {
                return Err(Problem::Domain(node.site));
            }

            self.slots[dst] = result;
        }

        Ok(self.slots[self.plan.output()])
    }
}
