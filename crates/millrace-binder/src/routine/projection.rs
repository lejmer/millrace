//! Selections are immutable routine handles. Allocate their entries once,
//! after model composition has established the enclosing activation layout.
use super::*;
use millrace_source::SourceSpan;
use millrace_symbols::MemberScope;
use millrace_type_checker::routine::inputs::{self, OpenInputs};

mod dispatch;
mod mapping;

pub(crate) use mapping::validate;

pub(super) const BASE: usize = model::composition::EXTERNAL / 2;

#[derive(Default)]
pub(super) struct Selections {
    open: OpenInputs,
    pub(super) samples: Vec<millrace_model_ir::economy::SampleIr>,
    pub(super) groups: sampling::Groups,
    pub(super) coordinates: Map<usize, usize>,
    pub(super) shared: Map<String, usize>,
    aliases: Map<usize, usize>,
    pending: Vec<Routine>,
    transforms: Vec<(usize, usize, mapping::Rules)>,
    end: usize,
    first: usize,
    dynamic: Vec<dispatch::Request>,
}

impl Selections {
    pub(super) fn lift(&mut self, entry: usize, f: &mut Routine) -> Checked<()> {
        self.open.register(entry, f).map_err(|site| Issue::new(site, E::TypeMismatch))
    }

    pub(super) fn remember(&mut self, entry: usize, f: &Routine) {
        if let [
            Statement { action: Action::Set(i, op), .. },
            Statement { action: Action::Return(j), .. },
        ] = f.body.as_slice()
            && i == j
            && let Some(id) = self.selection(op)
        {
            self.aliases.insert(entry, id);
        }
    }

    fn selection(&self, op: &Op) -> Option<usize> {
        match op {
            Op::Literal(V::Callable(i)) if (BASE..model::composition::EXTERNAL).contains(i) => Some(*i - BASE),
            Op::Constant(i) => self.aliases.get(i).copied(),
            _ => None,
        }
    }

    pub(super) fn active(&self) -> bool {
        self.end != 0
    }

    pub(super) fn install(&mut self, ir: &mut Routines) {
        if !self.pending.is_empty() {
            self.first = ir.entries.len();
            ir.entries.extend(self.pending.drain(..).rev());
            self.end = ir.entries.len();
        }
    }

    pub(super) fn interpret(self, ir: &mut Routines, base: usize) -> Checked<()> {
        for (src, dst, rule) in self.transforms {
            rule.specialize(ir, self.end, self.end - 1 - src, self.end - 1 - dst, &self.coordinates)?;
        }

        if self.dynamic.is_empty() {
            return Ok(());
        }

        let flow = millrace_type_checker::routine::selections::Sources::collect(ir);

        for (index, request) in self.dynamic.iter().enumerate() {
            let reachable = flow.targets(index);
            let candidates = (self.first..self.end).filter(|id| reachable.as_ref().is_none_or(|set| set.contains(id)));

            request.link(index, ir, base, candidates, &self.coordinates)?;
        }

        Ok(())
    }
}

impl<'a> Builder<'_, 'a> {
    pub(super) fn projection_scope(&self, key: &str) -> bool {
        self.members.is_some_and(|members| {
            let prefix = format!("{key}.");

            key == "self"
                || members
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|(k, _)| k.starts_with(&prefix))
        })
    }

    pub(super) fn project(&mut self, head: Node<'a>, list: Node<'a>) -> Checked<Slot> {
        let members = self.members.ok_or_else(|| issue(head, E::Inaccessible))?;
        let published: MemberScope;

        let scope = if head.text() == "self" {
            members
        } else {
            let prefix = format!("{}.", head.text());

            published = members
                .range(prefix.clone()..)
                .take_while(|(name, _)| name.starts_with(&prefix))
                .filter_map(|(name, value)| name.strip_prefix(&prefix).map(|key| (key.into(), value.clone())))
                .collect();

            &published
        };

        let mut b = Builder::definition(self.world, &self.inst, scope, "<projection>");
        let mut selected = vec![];

        for arg in args(list) {
            if arg.name().is_some() {
                return Err(issue(arg, E::InvalidCall));
            }

            selected.push(b.value(expr(arg)?, None)?);
        }

        let result = match selected.as_slice() {
            [] => return Err(issue(list, E::Missing)),
            [only] => *only,
            _ => {
                let ty = T::Tuple(selected.iter().map(|i| b.ty(*i).clone()).collect());

                b.emit(list, ty, Op::Record(selected.into()))
            }
        };

        b.f.result = b.ty(result).clone();
        b.push(list, Action::Return(result));

        let mut f = b.f;

        inputs::lift(&mut f, &self.world.projections.open).map_err(|s| Issue::new(s, E::TypeMismatch))?;
        f.callable = true;

        self.handle(list, f)
    }

    fn handle(&mut self, site: Node<'a>, f: Routine) -> Checked<Slot> {
        let t = T::Model(f.parameters.clone(), f.result.clone().into());
        let index = self.world.projections.pending.len();

        if index >= 65536 {
            return Err(issue(site, E::ResourceLimit));
        }

        self.world.projections.pending.push(f);

        Ok(self.emit(site, t, Op::Literal(V::Callable(BASE + index))))
    }

    pub(super) fn bind_selection(&mut self, list: Node<'a>, v: Slot) -> Checked<Slot> {
        let T::Model(params, result) = self.ty(v).clone() else {
            return Err(issue(list, E::TypeMismatch));
        };

        let labels = params.iter().map(|(key, _, _)| (key.as_ref(), false)).collect::<Vec<_>>();
        let mut values = vec![];

        for (i, n) in call::order(list, &labels)? {
            values.push((i, self.expect(n, &params[i].1)?));
        }

        if values.is_empty() {
            return Err(issue(list, E::Missing));
        }

        values.sort_by_key(|p| p.0);

        let rest = params
            .iter()
            .enumerate()
            .filter(|(i, _)| values.binary_search_by_key(i, |p| p.0).is_err())
            .map(|(_, p)| p.clone())
            .collect();

        Ok(self.emit(list, T::Model(rest, result), Op::Bind { model: v, values: values.into() }))
    }

    pub(super) fn demand(&mut self, n: Node<'a>, v: Slot) -> Checked<Slot> {
        let T::Model(params, result) = self.ty(v) else {
            return Err(issue(n, E::TypeMismatch));
        };

        if !params.is_empty() {
            return Err(issue(n, E::Missing));
        }

        Ok(self.emit(n, (**result).clone(), Op::Call { callee: v, arguments: Box::new([]) }))
    }

    pub(super) fn interpret(&mut self, n: Node<'a>, v: Slot) -> Checked<Slot> {
        let path = n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?;
        let symbol = self.symbol(path, &crate::index::path(path))?;

        let source = self.f.body.iter().rev().find_map(|s| match &s.action {
            Action::Set(dst, op) if *dst == v => self.world.projections.selection(op),
            _ => None,
        });

        let rules = mapping::resolve(self.world, &symbol, n)?;

        let Some(source) = source else {
            let T::Model(ps, out) = self.ty(v).clone() else {
                return Err(issue(n, E::TypeMismatch));
            };

            let t = T::Model(rules.parameters(&ps), rules.ty(&out).into());
            let index = self.world.projections.dynamic.len();

            self.world
                .projections
                .dynamic
                .push(dispatch::Request { rules, inputs: ps, result: (*out).clone() });

            return Ok(self.emit(
                n,
                t,
                Op::Interpret {
                    model: v,
                    targets: vec![(index, usize::MAX)].into(),
                },
            ));
        };

        let selections = &mut self.world.projections;
        let mut f = selections.pending[source].clone();

        f.parameters = rules.parameters(&f.parameters);
        f.result = rules.ty(&f.result);
        selections.transforms.push((source, selections.pending.len(), rules));

        self.handle(n, f)
    }
}
