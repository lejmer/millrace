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
    guards: Box<[usize]>,
    output: usize,
}

impl Kernel {
    pub fn checked(inputs: usize, nodes: Vec<Node>, output: usize) -> Result<Self, Problem> {
        if output >= inputs.checked_add(nodes.len()).ok_or(Problem::Shape)? {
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

        let mut masks = Vec::new();

        let compact = inputs <= u64::BITS as usize;

        if compact {
            masks.try_reserve_exact(inputs + nodes.len()).map_err(|_| Problem::Limit)?;
            masks.extend((0..inputs).map(|i| 1u64 << i));
        }

        let mut guards = Vec::new();
        let mut stack = vec![];

        // A guarded temporary is only visible inside its arm or at the
        // corresponding join. Inactive slots may still contain prior values.
        let mut closed = vec![false; nodes.len()];

        if nodes.iter().any(|n| matches!(n.op, Op::Gate(_))) {
            guards.resize(nodes.len(), usize::MAX);
        }

        for (i, node) in nodes.iter().enumerate() {
            if let Op::Join(positive) = node.op {
                if stack.pop() != Some((node.a, positive)) {
                    return Err(Problem::Shape);
                }

                closed[node.a - inputs] = true;
            }

            if let Some(&(gate, _)) = stack.last() {
                guards[i] = gate;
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
                if node.a >= inputs + i || node.b >= inputs + i {
                    return Err(Problem::Shape);
                }

                for operand in [node.a, node.b] {
                    if let Some(&gate) = guards.get(operand.wrapping_sub(inputs))
                        && gate != usize::MAX
                        && closed[gate - inputs]
                        && !(matches!(node.op, Op::Join(_)) && node.b == operand && gate == node.a)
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

                if compact {
                    masks[node.a] | masks[node.b]
                } else {
                    0
                }
            };

            if compact {
                let control = guards.get(i).filter(|g| **g != usize::MAX).map_or(0, |g| masks[*g]);

                masks.push(mask | control);
            }
        }

        if !stack.is_empty() || guards.get(output.wrapping_sub(inputs)).is_some_and(|g| *g != usize::MAX) {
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
        self.guards.get(index).filter(|g| **g != usize::MAX).copied()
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

    pub fn slots(&self) -> usize {
        self.inputs + self.nodes.len()
    }

    /// Check differentiation with respect to the leading parameters.
    pub fn check_derivative(&self, parameters: usize) -> Result<(), Problem> {
        if parameters > self.inputs {
            return Err(Problem::Shape);
        }

        let mut active = self.activity();

        active.select(|i| i < parameters);

        for (i, node) in self.nodes.iter().enumerate() {
            if matches!(node.op, Op::Indicator) && active.contains(self.inputs + i) {
                return Err(Problem::Nondifferentiable(node.site));
            }
        }

        Ok(())
    }

    pub fn activity(&self) -> Activity<'_> {
        Activity {
            plan: self,
            selected: 0,
            flags: if self.masks.is_empty() {
                vec![false; self.slots()]
            } else {
                vec![]
            },
        }
    }
}

/// A word mask for small kernels. For wider graphs propagate activity
/// through the DAG in one pass, without a slots-by-inputs bit matrix.
pub struct Activity<'a> {
    plan: &'a Kernel,
    selected: u64,
    flags: Vec<bool>,
}

impl Activity<'_> {
    pub fn select(&mut self, mut include: impl FnMut(usize) -> bool) -> bool {
        if self.flags.is_empty() {
            self.selected = 0;

            for i in 0..self.plan.inputs {
                if include(i) {
                    self.selected |= 1u64 << i;
                }
            }

            return self.selected != 0;
        }

        let mut any = false;

        for i in 0..self.plan.inputs {
            self.flags[i] = include(i);
            any |= self.flags[i];
        }

        for (i, node) in self.plan.nodes.iter().enumerate() {
            let data = !matches!(node.op, Op::Constant(_)) && (self.flags[node.a] || self.flags[node.b]);

            self.flags[self.plan.inputs + i] = data || self.plan.guard(i).is_some_and(|g| self.flags[g]);
        }

        any
    }

    #[inline]
    pub fn contains(&self, slot: usize) -> bool {
        if self.flags.is_empty() {
            self.plan.masks[slot] & self.selected != 0
        } else {
            self.flags[slot]
        }
    }
}
