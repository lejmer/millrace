//! Monomorphise the reachable typed computation once per interpretation.
//! Handler bodies execute in the target domain and are never reinterpreted.
use millrace_expression_ir::routine::*;
use millrace_numerics::Number;
use millrace_source::SourceSpan;
use millrace_symbols::Inputs;
use millrace_symbols::{Domain, Type};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKey {
    Constant,
    Primitive(Builtin),
    Function(usize),
    Sample(usize),
}

pub struct Handler {
    pub operation: OperationKey,
    pub entry: usize,
    pub signature: Type,
}

impl Handler {
    pub fn accepts<'a>(&self, args: impl Iterator<Item = &'a Type>, out: &Type) -> bool {
        matches!(&self.signature,Type::Callable(ps,t) if **t==*out && ps.iter().map(|p|&p.1).eq(args))
    }
}

pub struct Interpretation {
    pub source: Type,
    pub target: Type,
    pub handlers: Vec<Handler>,
}

impl Interpretation {
    pub fn ty(&self, t: &Type) -> Type {
        if *t == self.source {
            return self.target.clone();
        }

        match t {
            Type::Tuple(items) => Type::Tuple(items.iter().map(|i| self.ty(i)).collect()),
            Type::Callable(ps, out) => Type::Callable(self.parameters(ps), self.ty(out).into()),
            Type::Sequence(inner) => Type::Sequence(self.ty(inner).into()),
            Type::Nullable(inner) => Type::Nullable(self.ty(inner).into()),
            _ => t.clone(),
        }
    }

    pub fn parameters(&self, ps: &Inputs) -> Inputs {
        ps.iter().map(|(key, t, pos)| (key.clone(), self.ty(t), *pos)).collect()
    }

    pub fn specialize(
        &self,
        ir: &mut Routines,
        base: usize,
        source: usize,
        destination: usize,
        coordinates: &BTreeMap<usize, usize>,
    ) -> Result<(), SourceSpan> {
        let mut pass = Pass {
            rules: self,
            base,
            clones: BTreeMap::new(),
            pending: vec![(source, destination)],
            remaining: 1_000_000,
            sample_handler: None,
        };

        pass.clones.insert(source, destination);

        while let Some((src, dst)) = pass.pending.pop() {
            let mut f = ir.entries[src].clone();
            let site = f.body.first().map(|s| s.site);

            if let Some(site) = site {
                pass.remaining = pass.remaining.checked_sub(f.slots.len()).ok_or(site)?;
            }

            f.parameters = self.parameters(&f.parameters);
            f.result = self.ty(&f.result);

            let original = std::mem::take(&mut f.slots);

            f.slots = original.iter().map(|t| self.ty(t)).collect();

            if let Some(&coordinate) = coordinates.get(&src) {
                pass.sample(&mut f, coordinate)?;
            }

            pass.block(ir, &original, &mut f.slots, &mut f.body)?;

            if let Some((id, slot, _, site)) = pass.sample_handler.take() {
                f.body.insert(
                    0,
                    Statement {
                        site,
                        action: Action::Set(slot, Op::Literal(Data::Callable(id))),
                    },
                );
            }

            ir.entries[dst] = f;
        }

        Ok(())
    }
}

struct Pass<'a> {
    rules: &'a Interpretation,
    base: usize,
    clones: BTreeMap<usize, usize>,
    pending: Vec<(usize, usize)>,
    remaining: usize,
    sample_handler: Option<(usize, usize, usize, SourceSpan)>,
}

use Operation as Op;
use OperationKey as Key;

impl Pass<'_> {
    fn entry(&mut self, ir: &mut Routines, id: usize, at: SourceSpan) -> Result<usize, SourceSpan> {
        if let Some(&known) = self.clones.get(&id) {
            return Ok(known);
        }

        if self.clones.len() >= 65536 {
            return Err(at);
        }

        let index = ir.entries.len();
        let f = ir.entries.get(id).ok_or(at)?;

        ir.entries.push(Routine {
            name: f.name.clone(),
            callable: f.callable,
            parameters: Default::default(),
            result: Type::Bool,
            body: vec![],
            slots: vec![],
        });

        self.pending.push((id, index));
        self.clones.insert(id, index);

        Ok(index)
    }

    fn handler(
        &self,
        key: Key,
        slots: &[Type],
        args: &[usize],
        out: &Type,
        at: SourceSpan,
    ) -> Result<(usize, Type), SourceSpan> {
        let mut candidates = self
            .rules
            .handlers
            .iter()
            .filter(|h| h.operation == key && h.accepts(args.iter().map(|&i| &slots[i]), out));

        let handler = candidates.next().ok_or(at)?;

        if candidates.next().is_some() {
            return Err(at);
        }

        Ok((self.base + handler.entry, handler.signature.clone()))
    }

    // A sampler rule consumes the transformed explicit arguments and a
    // joint coordinate identity. Never lift a realized draw as a constant.
    fn sample(&mut self, f: &mut Routine, coordinate: usize) -> Result<(), SourceSpan> {
        // The last call in a sample definition is the explicit sampler.
        let mut ports = Vec::new();
        let mut site = None;
        let mut sampler = None;

        for statement in &f.body {
            match &statement.action {
                Action::Set(i, Op::Port(_) | Op::IntegerDraw { .. }) => {
                    ports.push(*i);

                    site = Some(statement.site)
                }
                Action::Set(_, Op::Call { callee, .. }) => sampler = Some(*callee),
                _ => {}
            }
        }

        let Some(at) = site else {
            return Ok(());
        };

        let callee = sampler.ok_or(at)?;
        let mut function = None;

        for statement in &mut f.body {
            if let Action::Set(slot, Op::Literal(Data::Callable(id))) = &statement.action
                && *slot == callee
            {
                function = Some(id.checked_sub(self.base).ok_or(at)?);
                f.slots[callee] = Type::number(Domain::Int);
                statement.action = Action::Set(callee, Op::Literal(Data::Num(Number::Int(coordinate as i64))));
                break;
            }
        }

        let key = Key::Sample(function.ok_or(at)?);

        f.body
            .retain(|s| !matches!(s.action, Action::Set(_, Op::Port(_) | Op::IntegerDraw { .. })));

        self.replace_sample(f, callee, key, &ports, at)
    }

    fn replace_sample(
        &mut self,
        f: &mut Routine,
        callee: usize,
        key: Key,
        ports: &[usize],
        at: SourceSpan,
    ) -> Result<(), SourceSpan> {
        for statement in &mut f.body {
            if let Action::Set(dst, Op::Call { callee: slot, arguments }) = &mut statement.action
                && *slot == callee
            {
                *arguments = std::iter::once(callee)
                    .chain(arguments.iter().copied().filter(|i| !ports.contains(i)))
                    .collect();

                let (entry, signature) = self.handler(key, &f.slots, arguments, &f.slots[*dst], at)?;

                *slot = f.slots.len();
                f.slots.push(signature);

                // Add this handler after transforming the ordinary argument expressions.
                self.sample_handler = Some((entry, *slot, callee, at));

                return Ok(());
            }
        }

        Err(at)
    }

    fn block(
        &mut self,
        ir: &mut Routines,
        original: &[Type],
        slots: &mut Vec<Type>,
        body: &mut Vec<Statement>,
    ) -> Result<(), SourceSpan> {
        let mut fixed = BTreeMap::new();

        for mut s in std::mem::take(body) {
            let site = s.site;

            self.remaining = self.remaining.checked_sub(1).ok_or(site)?;

            match &mut s.action {
                Action::If { test, yes, no } => {
                    if slots[*test] != Type::Bool {
                        return Err(site);
                    }

                    if let Some(&taken) = fixed.get(test) {
                        let branch = if taken {
                            yes
                        } else {
                            no
                        };

                        self.block(ir, original, slots, branch)?;
                        body.append(branch);
                        fixed.clear();
                        continue;
                    }

                    self.block(ir, original, slots, yes)?;
                    self.block(ir, original, slots, no)?;
                    fixed.clear();
                }
                Action::While { body: inner, prefix, .. } => {
                    let mut suffix = inner.split_off(*prefix);

                    self.block(ir, original, slots, inner)?;
                    *prefix = inner.len();
                    self.block(ir, original, slots, &mut suffix)?;
                    inner.append(&mut suffix);
                    fixed.clear();
                }
                Action::Block { body: inner, .. } | Action::For { body: inner, .. } => {
                    self.block(ir, original, slots, inner)?;
                    fixed.clear();
                }
                Action::Set(dst, op) => {
                    fixed.remove(dst);

                    let changed = original[*dst] != slots[*dst];

                    let (key, args) = match op {
                        Op::Literal(Data::Callable(id)) => {
                            if let Some(local) = id.checked_sub(self.base)
                                && self.rules.handlers.iter().any(|h| h.operation == Key::Function(local))
                            {
                                let Type::Callable(ps, out) = &slots[*dst] else {
                                    return Err(site);
                                };

                                let h = self
                                    .rules
                                    .handlers
                                    .iter()
                                    .find(|h| {
                                        h.operation == Key::Function(local) && h.accepts(ps.iter().map(|p| &p.1), out)
                                    })
                                    .ok_or(site)?;

                                *id = self.base + h.entry;
                                slots[*dst] = h.signature.clone();
                            } else {
                                *id = self.entry(ir, *id, site)?;
                            }

                            body.push(s);
                            continue;
                        }
                        Op::Constant(id) => {
                            *id = self.entry(ir, *id, site)?;
                            body.push(s);
                            continue;
                        }
                        Op::Literal(Data::Num(Number::Int(_)))
                            if self.sample_handler.is_some_and(|(_, _, i, _)| i == *dst) =>
                        {
                            body.push(s);
                            continue;
                        }
                        Op::Literal(_) | Op::Port(_) | Op::IntegerDraw { .. } | Op::Origin if changed => {
                            let raw = slots.len();

                            slots.push(original[*dst].clone());
                            body.push(Statement { site, action: Action::Set(raw, op.clone()) });

                            (Key::Constant, vec![raw])
                        }
                        Op::Apply(kind, args, _) if changed || args.iter().any(|i| slots[*i] != original[*i]) => {
                            (Key::Primitive(*kind), args.to_vec())
                        }
                        Op::Literal(Data::Bool(value)) => {
                            fixed.insert(*dst, *value);
                            body.push(s);
                            continue;
                        }
                        Op::Field(i, _) if matches!(slots[*i], Type::Tuple(_)) => {
                            body.push(s);
                            continue;
                        }
                        Op::Field(i, _) if original[*i] != slots[*i] => return Err(site),
                        Op::Field(_, _) if changed => {
                            let raw = slots.len();

                            slots.push(original[*dst].clone());
                            body.push(Statement { site, action: Action::Set(raw, op.clone()) });

                            (Key::Constant, vec![raw])
                        }
                        Op::Record(items)
                            if !matches!(slots[*dst], Type::Tuple(_))
                                && items.iter().any(|i| slots[*i] != original[*i]) =>
                        {
                            return Err(site);
                        }
                        Op::Record(_) if changed && !matches!(slots[*dst], Type::Tuple(_)) => return Err(site),
                        Op::PerSecond(i) if changed || slots[*i] != original[*i] => return Err(site),
                        _ => {
                            body.push(s);
                            continue;
                        }
                    };

                    let (id, ty) = self.handler(key, slots, &args, &slots[*dst], site)?;

                    let callee = slots.len();

                    slots.push(ty);

                    body.push(Statement {
                        site,
                        action: Action::Set(callee, Op::Literal(Data::Callable(id))),
                    });

                    *op = Op::Call { callee, arguments: args.into() };
                }
                _ => {}
            }

            body.push(s);
        }

        Ok(())
    }
}
