//! One routine graph per mechanism. Each handler selects its own payload,
//! contract entries and guarded result demands from that graph.
use super::super::{
    creation::{account_money, provider_call},
    ordered,
};
use super::{
    Action, Binding, BoundaryIr, Builder, Checked, E, HandlerIr, Instance, K, Map, MemberScope, Node, Op, ProposalIr,
    Role, Routines, T, Token, World, clock, effect, expr, issue, marker, name, path,
};
use millrace_model_ir::dynamics::TriggerIr;
use millrace_model_ir::dynamics::{DemandKind, HandlerDemandIr};
use std::collections::BTreeSet;

mod clocks;

impl Binding {
    // Callable specializations follow the complete set of local entries.
    pub(crate) fn extra_entries(index: &crate::Index, module: &str, n: Node<'_>) -> usize {
        n.descendants()
            .map(|d| match d.kind() {
                K::Next | K::Posting | K::State | K::When => 1,
                K::Driver => 2,
                K::Definition if d.parent().is_some_and(|p| p.kind() == K::Effects) => 1,
                K::Sample => crate::routine::sampling::entries(index, module, d, true),
                K::Process => {
                    d.child(K::Arguments).map_or(0, |a| crate::routine::args(a).count())
                        + usize::from(
                            d.parts()
                                .find(|p| p.kind() == K::Path)
                                .is_some_and(|p| path(p) == "CompoundPoisson"),
                        )
                }
                K::Trigger | K::Periodic | K::Schedule | K::Occurrence if d.child(K::Effects).is_some() => {
                    2 + d.parts().filter(|n| n.kind() == K::Guard).count()
                }
                K::Send => 1,
                _ => 0,
            })
            .sum()
    }

    pub(crate) fn account_read<'a>(
        &mut self,
        b: &mut Builder<'_, 'a>,
        e: Node<'a>,
        expected: Option<&T>,
        ir: &mut Routines,
    ) -> Checked<Option<usize>> {
        let Some((op @ ("posted" | "available"), arg)) = provider_call(b.world.types.index, &b.inst.symbol.module, e)
        else {
            return Ok(None);
        };

        let value = expr(arg)?;

        if arg.name().is_some() || value.kind() != K::Postfix || value.parts().count() != 1 {
            return Err(issue(arg, E::InvalidCall));
        }

        let key = name(value)?;

        let port = self
            .ports
            .iter()
            .find(|p| p.name == key && matches!(p.role, Role::Input | Role::Parameter))
            .ok_or_else(|| issue(value, E::Inaccessible))?;

        let ty = account_money(&port.ty, value)?;

        if expected.is_some_and(|t| *t != ty) {
            return Err(issue(e, E::TypeMismatch));
        }

        let first = ir.ports.len();

        ir.ports.push(ty.clone());

        self.ports.push(BoundaryIr {
            name: format!("<{op}:{first}>"),
            role: Role::AccountRead { port: key.into(), available: op == "available" },
            ty: ty.clone(),
            fields: vec![ty.clone()],
            first,
            width: 1,
            site: e.significant_span(),
        });

        Ok(Some(b.emit(e, ty, Op::Port(first))))
    }

    pub(super) fn bind_handlers<'a>(
        &mut self,
        world: &mut World<'a>,
        scope: &Instance<'a>,
        members: &MemberScope,
        ir: &mut Routines,
        contracts: (usize, usize),
    ) -> Checked<()> {
        let n = scope.source;
        let explicit = n.parts().any(|d| d.kind() == K::Trigger && d.child(K::Effects).is_some());
        let mut common = members.clone();
        let base = ir.ports.len();

        // A postcondition reads its captured guards after the physical ports.
        // Reserve that region before allocating any handler-local mark slots.
        let guards = n
            .parts()
            .map(|d| d.parts().filter(|x| x.kind() == K::Guard).count())
            .max()
            .unwrap_or(0);

        ir.ports.resize(base + guards, T::Bool);

        if explicit {
            for key in &self.payload {
                common.remove(key);
            }
        }

        let mut processes = Map::new();

        for process in n.parts().filter(|x| x.kind() == K::Process) {
            if processes.insert(name(process)?, process).is_some() {
                return Err(issue(process, E::Duplicate));
            }
        }

        let mut handlers = vec![];

        let mut body = Body {
            groups: Map::new(),
            binding: self,
            world,
            scope,
            ir,
        };

        for block in std::iter::once(n)
            .filter(|_| {
                !explicit
                    && (n.child(K::Trigger).is_some()
                        || n.parts().any(effect)
                        || !n.parts().any(|d| matches!(d.kind(), K::Schedule | K::Periodic | K::Occurrence)))
            })
            .chain(n.parts().filter(|d| {
                matches!(d.kind(), K::Schedule | K::Periodic | K::Occurrence) || explicit && d.kind() == K::Trigger
            }))
        {
            let mut h = HandlerIr {
                site: Some(block.significant_span()),
                ..Default::default()
            };

            let mut visible = common.clone();

            if matches!(block.kind(), K::Occurrence | K::Schedule | K::Periodic) {
                for key in &self.payload {
                    visible.remove(key);
                }
            }

            let mut sites = BTreeSet::new();

            for sample in block.descendants().filter(|n| n.kind() == K::Sample) {
                if !sites.insert(name(sample)?) {
                    return Err(issue(sample, E::Duplicate));
                }
            }

            let actions = if block.kind() == K::Trigger {
                let key = name(block)?;

                h.inbox = Some(key.to_owned());
                visible.insert(key.to_owned(), members[key].clone());
                body.contracts(block, &visible, &mut h, base, contracts)?;

                block.child(K::Effects).unwrap()
            } else if block.kind() == K::Mechanism || block.kind() == K::Model {
                block
            } else {
                body.contracts(block, &visible, &mut h, base, contracts)?;

                match block.kind() {
                    K::Schedule => h.minute = Some(clock(block)?),
                    K::Periodic => {
                        let period = super::duration(block, 0)?;

                        if period.amount == 0 {
                            return Err(issue(block, E::Domain));
                        }

                        let after = if marker(block, Token::After) {
                            super::duration(block, 1)?
                        } else {
                            period
                        };

                        h.clock = Some(TriggerIr::Periodic { period, after });
                    }
                    K::Occurrence => {
                        let key = path(block.child(K::Path).ok_or_else(|| issue(block, E::Missing))?);
                        let process = processes.remove(key.as_str()).ok_or_else(|| issue(block, E::Unknown))?;

                        body.process(process, block, &mut visible, &mut h)?;
                    }
                    _ => return Err(issue(block, E::Unsupported)),
                }

                block.child(K::Effects).ok_or_else(|| issue(block, E::Missing))?
            };

            body.actions(actions, &mut visible, &mut h, None)?;
            handlers.push(h);
        }

        if let Some((_, process)) = processes.into_iter().next() {
            return Err(issue(process, E::Missing));
        }

        self.handlers = handlers;

        Ok(())
    }
}

struct Body<'a, 'b> {
    groups: crate::routine::sampling::Groups,
    binding: &'b Binding,
    world: &'b mut World<'a>,
    scope: &'b Instance<'a>,
    ir: &'b mut Routines,
}

fn select(h: &mut HandlerIr, id: usize, guard: Option<usize>) -> usize {
    let i = h.entries.len();

    h.entries.push(HandlerDemandIr { entry: id, guard, kind: DemandKind::Scalar });

    i
}

impl<'a> Body<'a, '_> {
    fn expression(&mut self, n: Node<'a>, want: Option<&T>, members: &MemberScope) -> Checked<usize> {
        let mut b = Builder::definition(self.world, self.scope, members, "<demand>");
        let e = expr(n)?;

        if n.kind() == K::Definition {
            b.obligations(n, false)?;
        }

        let v = if let Some(t) = want {
            b.expect(e, t)?
        } else {
            b.value(e, None)?
        };

        b.f.result = b.ty(v).clone();
        b.member_exit(n, n, v, 0)?;
        b.push(e, Action::Return(v));

        let id = self.ir.entries.len();

        self.ir.entries.push(b.f);

        Ok(id)
    }

    fn contracts(
        &mut self,
        n: Node<'a>,
        members: &MemberScope,
        h: &mut HandlerIr,
        base: usize,
        common: (usize, usize),
    ) -> Checked<()> {
        let first = self.ir.entries.len();

        for guard in n.parts().filter(|d| d.kind() == K::Guard) {
            self.expression(guard, Some(&T::Bool), members)?;
        }

        let before = self.ir.entries.len();

        h.captures = first..before;
        debug_assert!(self.ir.ports.len() >= base + h.captures.len());

        for post in [false, true] {
            let mut b = Builder::definition(self.world, self.scope, members, "<handler>");

            let ok = b.emit(
                n,
                T::Bool,
                Op::Constant(if post {
                    common.1
                } else {
                    common.0
                }),
            );

            if post {
                for i in 0..h.captures.len() {
                    let v = b.emit(n, T::Bool, Op::Port(base + i));

                    b.guards.push(v);
                }
            } else {
                b.guard_base = Some(first);
            }

            b.obligations(n, post)?;
            b.push(n, Action::Return(ok));
            self.ir.entries.push(b.f);
        }

        h.contracts = Some((before, before + 1));

        Ok(())
    }

    fn actions(
        &mut self,
        block: Node<'a>,
        members: &mut MemberScope,
        h: &mut HandlerIr,
        guard: Option<usize>,
    ) -> Checked<()> {
        let start = h.effects.len();
        let mut writes = BTreeSet::new();

        if block.kind() == K::Effects {
            let mut locals = BTreeSet::new();

            for d in block
                .parts()
                .filter(|x| matches!(x.kind(), K::Definition | K::Sample | K::Instance))
            {
                let k = name(d)?;

                if members.contains_key(k)
                    || members
                        .keys()
                        .any(|key| key.strip_prefix(k).is_some_and(|tail| tail.starts_with('.')))
                    || self.binding.endpoints.contains_key(k)
                    || !locals.insert(k)
                {
                    return Err(issue(d, E::Duplicate));
                }
            }

            for (key, d) in ordered(block, false)? {
                if d.decl.kind() == K::Instance {
                    super::super::composition::install(self.world, self.scope, members, self.ir, d.decl, "", None)?;
                    continue;
                }

                let t = d
                    .decl
                    .child(K::Type)
                    .map(|t| self.world.types.resolve(&self.scope.symbol.module, t, &self.scope.env))
                    .transpose()?;

                if d.decl.kind() == K::Sample {
                    self.sample(d.decl, t.ok_or_else(|| issue(d.decl, E::Missing))?, members, h, guard)?;
                    continue;
                }

                let id = self.expression(d.decl, t.as_ref(), members)?;

                members.insert(key.to_owned(), (id, self.ir.entries[id].result.clone()));
            }
        }

        for d in block
            .parts()
            .filter(|n| effect(*n) || matches!(n.kind(), K::When | K::Send | K::Advance))
        {
            let proposal = match d.kind() {
                K::Advance => {
                    let key = name(d)?;
                    let changes = self.binding.updates.get(key).ok_or_else(|| issue(d, E::Inaccessible))?;

                    if !writes.insert(key) {
                        return Err(issue(d, E::Duplicate));
                    }

                    for (state, entry) in changes {
                        let value = select(h, *entry, guard);

                        h.effects.push((guard, ProposalIr::Next(state.clone(), value)));
                    }

                    continue;
                }
                K::When => {
                    let id = self.expression(d, Some(&T::Bool), members)?;
                    let g = select(h, id, guard);

                    h.entries[g].kind = DemandKind::Predicate;

                    self.actions(
                        d.child(K::Effects).ok_or_else(|| issue(d, E::Missing))?,
                        &mut members.clone(),
                        h,
                        Some(g),
                    )?;

                    continue;
                }
                K::Check => {
                    let key = path(d.child(K::Path).ok_or_else(|| issue(d, E::Missing))?);

                    if (h.minute.is_some() || h.clock.is_some()) && self.binding.payload.contains(&key) {
                        return Err(issue(d, E::Inaccessible));
                    }

                    let (id, ty) = members.get(&key).ok_or_else(|| issue(d, E::Unknown))?;

                    if ty != &T::Bool
                        || self.binding.ports.iter().any(|p| p.name == key)
                        || self.scope.source.parts().any(|m| {
                            matches!(m.kind(), K::Constant | K::Premise) && m.name().is_some_and(|n| n.text() == key)
                        })
                    {
                        return Err(issue(d, E::TypeMismatch));
                    }

                    ProposalIr::Check(select(h, *id, guard))
                }
                K::Next => {
                    let key = name(d)?;

                    let port = self
                        .binding
                        .ports
                        .iter()
                        .find(|p| p.name == key && matches!(p.role, Role::State))
                        .ok_or_else(|| issue(d, E::Inaccessible))?;

                    if !writes.insert(key) {
                        return Err(issue(d, E::Duplicate));
                    }

                    let id = self.expression(d, Some(&port.ty), members)?;

                    ProposalIr::Next(key.into(), select(h, id, guard))
                }
                K::Transfer => {
                    let mut labels = Map::new();

                    for arg in d.parts().filter(|a| a.kind() == K::Posting) {
                        let key = if marker(arg, Token::From) {
                            "from"
                        } else {
                            name(arg)?
                        };

                        let id = self.expression(arg, None, members)?;

                        if labels.insert(key, select(h, id, guard)).is_some() {
                            return Err(issue(arg, E::Duplicate));
                        }
                    }

                    if labels.len() != 3 {
                        return Err(issue(d, E::InvalidCall));
                    }

                    let get = |key| labels.get(key).copied().ok_or_else(|| issue(d, E::InvalidCall));

                    ProposalIr::Transfer {
                        from: get("from")?,
                        to: get("to")?,
                        amount: get("amount")?,
                    }
                }
                K::Send => {
                    let key = name(d)?;

                    let endpoint = self
                        .binding
                        .endpoints
                        .get(key)
                        .filter(|p| p.outgoing)
                        .ok_or_else(|| issue(d, E::Inaccessible))?;

                    if endpoint.command
                        && h.effects
                            .iter()
                            .any(|(_, effect)| matches!(effect,ProposalIr::Send{port,..} if port==key))
                    {
                        return Err(issue(d, E::Duplicate).with_related(endpoint.site));
                    }

                    let ty = T::Nominal(endpoint.event.qualified().into(), Default::default());
                    let event = self.expression(d, Some(&ty), members)?;
                    let value = select(h, event, guard);

                    h.entries[value].kind = DemandKind::Event(endpoint.clone());

                    ProposalIr::Send {
                        port: key.to_owned(),
                        value,
                        site: d.significant_span(),
                    }
                }
                _ => unreachable!(),
            };

            h.effects.push((guard, proposal));
        }

        if block.kind() == K::Effects && h.effects.len() == start {
            return Err(issue(block, E::Missing));
        }

        Ok(())
    }
}
