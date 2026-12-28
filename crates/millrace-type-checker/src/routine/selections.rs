//! Backwards flow of model handles. Restrict a higher-order interpretation
//! to the arguments which can reach its receiver. An opaque aggregate or
//! indirect call conservatively retains every type-compatible target.
use millrace_expression_ir::routine::{Action, Data, Operation as Op, Routines, Statement};
use millrace_symbols::Type;
use std::collections::{BTreeMap, BTreeSet};

type Local = (usize, usize);

const RESULT: usize = usize::MAX;

#[derive(Default)]
pub struct Sources {
    edges: BTreeMap<Local, Vec<Local>>,
    values: BTreeMap<Local, usize>,
    unknown: BTreeSet<Local>,
    demands: BTreeMap<usize, Vec<Local>>,
}

impl Sources {
    pub fn collect(ir: &Routines) -> Self {
        let mut sources = Self::default();

        for (id, routine) in ir.entries.iter().enumerate() {
            sources.block(ir, id, &routine.body, &mut Vec::new());
        }

        sources
    }

    pub fn targets(&self, index: usize) -> Option<BTreeSet<usize>> {
        let mut pending = self.demands.get(&index)?.clone();
        let mut seen = BTreeSet::new();
        let mut targets = BTreeSet::new();

        while let Some(local) = pending.pop() {
            if !seen.insert(local) {
                continue;
            }

            if self.unknown.contains(&local) {
                return None;
            }

            if let Some(id) = self.values.get(&local) {
                targets.insert(*id);
            }

            if let Some(edges) = self.edges.get(&local) {
                pending.extend(edges);
            }
        }

        Some(targets)
    }

    fn edge(&mut self, dst: Local, src: Local) {
        self.edges.entry(dst).or_default().push(src);
    }

    fn block(&mut self, ir: &Routines, id: usize, statements: &[Statement], blocks: &mut Vec<usize>) {
        let f = &ir.entries[id];
        let model = |slot: usize| matches!(f.slots.get(slot), Some(Type::Model(..)));

        for s in statements {
            match &s.action {
                Action::Set(dst, Op::Call { callee, arguments }) => {
                    if !model(*dst) && !arguments.iter().copied().any(model) {
                        continue;
                    }

                    if let Some(&entry) = self.values.get(&(id, *callee)) {
                        for (i, &slot) in arguments.iter().enumerate() {
                            if model(slot) {
                                self.edge((entry, i), (id, slot));
                            }
                        }

                        if model(*dst) {
                            self.edge((id, *dst), (entry, RESULT));
                        }
                    } else {
                        if model(*dst) {
                            self.unknown.insert((id, *dst));
                        }

                        if arguments.iter().copied().any(model) {
                            for (entry, other) in ir.entries.iter().enumerate() {
                                if matches!(f.slots.get(*callee),Some(Type::Callable(ps,t)) if other.parameters==*ps && other.result==**t)
                                {
                                    for (i, &slot) in arguments.iter().enumerate() {
                                        if model(slot) {
                                            self.edge((entry, i), (id, slot));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Action::Set(dst, Op::Literal(Data::Callable(entry))) => {
                    self.values.insert((id, *dst), *entry);
                }
                Action::Set(dst, op) if model(*dst) => match op {
                    Op::Bind { model: v, .. } | Op::Copy(v) => self.edge((id, *dst), (id, *v)),
                    Op::Constant(entry) => self.edge((id, *dst), (*entry, RESULT)),
                    Op::Interpret { model: v, targets } => {
                        if let [(index, usize::MAX)] = targets.as_ref() {
                            self.demands.entry(*index).or_default().push((id, *v));
                        }

                        self.unknown.insert((id, *dst));
                    }
                    _ => {
                        self.unknown.insert((id, *dst));
                    }
                },
                Action::Return(slot) if model(*slot) => self.edge((id, RESULT), (id, *slot)),
                Action::Yield(slot, distance) if model(*slot) => {
                    if let Some(&dst) = blocks.iter().rev().nth(*distance) {
                        self.edge((id, dst), (id, *slot));
                    }
                }
                Action::Block { result, body } => {
                    blocks.push(*result);
                    self.block(ir, id, body, blocks);
                    blocks.pop();
                }
                Action::If { yes, no, .. } => {
                    self.block(ir, id, yes, blocks);
                    self.block(ir, id, no, blocks);
                }
                Action::While { body, .. } | Action::For { body, .. } => self.block(ir, id, body, blocks),
                _ => {}
            }
        }
    }
}
