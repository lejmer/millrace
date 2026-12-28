//! Scalar specialisation of checked procedures. Operand indices refer
//! to the inputs followed by single-assignment destinations in order.
use millrace_source::SourceSpan;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Unsupported(Option<SourceSpan>),
    Limit,
    Shape,
    Domain(SourceSpan),
    Contract(SourceSpan),
    Nondifferentiable(SourceSpan),
}

#[derive(Clone, Copy, Debug)]
pub enum Op {
    Constant(f64),
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Exp,
    Ln,
    Cos,
    Sqrt,
    Erfc,
    Min,
    Max,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    Assert,
    Indicator,
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub op: Op,
    pub a: usize,
    pub b: usize,
    pub site: SourceSpan,
}

#[derive(Debug)]
pub struct Kernel {
    inputs: usize,
    nodes: Box<[Node]>,
    masks: Box<[u64]>,
    output: usize,
}

impl Kernel {
    pub fn checked(inputs: usize, nodes: Vec<Node>, output: usize) -> Result<Self, Problem> {
        if inputs > 64 || nodes.len() > 65536 || output >= inputs + nodes.len() {
            return Err(Problem::Shape);
        }

        // Comparisons have no real derivative. The only legal consumers
        // are contracts and explicit, derivative-checked indicators.
        let producer = |slot: usize| slot.checked_sub(inputs).map(|i| nodes[i].op);

        let real = |slot| {
            !matches!(
                producer(slot),
                Some(Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne | Op::Assert)
            )
        };

        if !real(output) {
            return Err(Problem::Shape);
        }

        let mut masks = Vec::with_capacity(inputs + nodes.len());

        masks.extend((0..inputs).map(|i| 1u64 << i));

        for node in &nodes {
            let mask = if let Op::Constant(x) = node.op {
                if !x.is_finite() || node.a != 0 || node.b != 0 {
                    return Err(Problem::Shape);
                }

                0
            } else {
                if node.a >= masks.len() || node.b >= masks.len() {
                    return Err(Problem::Shape);
                }

                match node.op {
                    Op::Assert | Op::Indicator => {
                        if node.a != node.b || real(node.a) || matches!(producer(node.a), Some(Op::Assert)) {
                            return Err(Problem::Shape);
                        }
                    }
                    _ if !real(node.a) || !real(node.b) => return Err(Problem::Shape),
                    _ => {}
                }

                masks[node.a] | masks[node.b]
            };

            masks.push(mask);
        }

        Ok(Self {
            inputs,
            nodes: nodes.into(),
            masks: masks.into(),
            output,
        })
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn inputs(&self) -> usize {
        self.inputs
    }

    pub fn output(&self) -> usize {
        self.output
    }

    /// Reject discontinuous dependencies before the first solver trial.
    pub fn check_derivative(&self, active: u64) -> Result<(), Problem> {
        for (i, node) in self.nodes.iter().enumerate() {
            if matches!(node.op, Op::Indicator) && self.masks[self.inputs + i] & active != 0 {
                return Err(Problem::Nondifferentiable(node.site));
            }
        }

        Ok(())
    }

    pub fn dependencies(&self) -> &[u64] {
        &self.masks
    }
}
