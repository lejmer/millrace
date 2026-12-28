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
    Sin,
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
    /// Open a short-circuit RHS. Store one if this arm is active.
    Gate(bool),
    /// Close the matching arm. The skipped result is the original test.
    Join(bool),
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
    guards: Box<[u32]>,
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
                Some(Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne | Op::Assert | Op::Gate(_) | Op::Join(_))
            )
        };

        if !real(output) {
            return Err(Problem::Shape);
        }

        let mut masks = Vec::with_capacity(inputs + nodes.len());

        masks.extend((0..inputs).map(|i| 1u64 << i));

        let mut guards = Vec::new();
        let mut stack = vec![];

        // A guarded temporary is only visible inside its arm or at the
        // corresponding join. Inactive slots may still contain prior values.
        let mut closed = vec![false; nodes.len()];

        if nodes.iter().any(|n| matches!(n.op, Op::Gate(_))) {
            guards.resize(nodes.len(), u32::MAX);
        }

        for (i, node) in nodes.iter().enumerate() {
            if let Op::Join(positive) = node.op {
                if stack.pop() != Some((node.a, positive)) {
                    return Err(Problem::Shape);
                }

                closed[node.a - inputs] = true;
            }

            if let Some(&(gate, _)) = stack.last() {
                guards[i] = gate as u32;
            }

            if let Op::Gate(positive) = node.op {
                stack.push((inputs + i, positive));
            }

            let mask = if let Op::Constant(x) = node.op {
                if !x.is_finite() || node.a != 0 || node.b != 0 {
                    return Err(Problem::Shape);
                }

                0
            } else {
                if node.a >= masks.len() || node.b >= masks.len() {
                    return Err(Problem::Shape);
                }

                for operand in [node.a, node.b] {
                    if let Some(&gate) = guards.get(operand.wrapping_sub(inputs))
                        && gate != u32::MAX
                        && closed[gate as usize - inputs]
                        && !(matches!(node.op, Op::Join(_)) && node.b == operand && gate as usize == node.a)
                    {
                        return Err(Problem::Shape);
                    }
                }

                match node.op {
                    Op::Join(_) if real(node.b) || matches!(producer(node.b), Some(Op::Assert)) => {
                        return Err(Problem::Shape);
                    }
                    Op::Join(_) => {}
                    Op::Assert | Op::Indicator | Op::Gate(_) => {
                        if node.a != node.b || real(node.a) || matches!(producer(node.a), Some(Op::Assert)) {
                            return Err(Problem::Shape);
                        }
                    }
                    _ if !real(node.a) || !real(node.b) => return Err(Problem::Shape),
                    _ => {}
                }

                masks[node.a] | masks[node.b]
            };

            let control = guards.get(i).filter(|g| **g != u32::MAX).map_or(0, |g| masks[*g as usize]);

            masks.push(mask | control);
        }

        if !stack.is_empty() || guards.get(output.wrapping_sub(inputs)).is_some_and(|g| *g != u32::MAX) {
            return Err(Problem::Shape);
        }

        Ok(Self {
            inputs,
            nodes: nodes.into(),
            masks: masks.into(),
            guards: guards.into(),
            output,
        })
    }

    pub fn guard(&self, index: usize) -> Option<usize> {
        self.guards.get(index).filter(|g| **g != u32::MAX).map(|g| *g as usize)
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
