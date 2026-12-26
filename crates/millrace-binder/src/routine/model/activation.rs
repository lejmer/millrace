//! Bind economic effects as demands on the same typed routines as pure outputs.
//! Boundary records are built from checked scalar ports inside the VM.
use super::{
    Action, Builder, Checked, Definition, E, Index, Instance, K, Map, MemberScope, Node, Op, Routines, Symbol, T,
    World, bind_inner, expr, issue, name, references,
};
use crate::index::path;
use crate::routine::{Token, args, marker};
use millrace_model_ir::dynamics::{ActivationIr, BoundaryIr, HandlerIr, ProposalIr, Role};
use millrace_symbols::Domain;
use std::collections::BTreeSet;

pub(super) struct Binding {
    pub(super) guards: std::ops::Range<usize>,
    ports: Vec<BoundaryIr>,
    handlers: Vec<HandlerIr>,
    payload: BTreeSet<String>,
    initial: Vec<(usize, Vec<usize>)>,
    pub(super) defaults: Map<String, usize>,
}

pub fn bind_activation<'a>(index: &'a Index, id: Symbol, n: Node<'a>) -> Checked<ActivationIr> {
    if !matches!(n.kind(), K::Mechanism | K::Model) {
        return Err(issue(n, E::TypeMismatch));
    }

    let endpoints = endpoints(index, &id.module, n)?;

    let mut binding = Binding {
        guards: 0..0,
        ports: vec![],
        handlers: vec![],
        payload: BTreeSet::new(),
        initial: vec![],
        defaults: Map::new(),
    };

    let model = bind_inner(index, id, n, super::Target::Dynamic(&mut binding))?;
    let computation = model.computation.unwrap();

    let outputs = model
        .outputs
        .into_iter()
        .map(|(key, (root, _))| (key, computation.entries[&root]))
        .collect();

    Ok(ActivationIr {
        endpoints,
        guards: binding.guards,
        initial: binding.initial,
        defaults: binding.defaults,
        computation,
        boundaries: binding.ports,
        handlers: binding.handlers,
        outputs,
    })
}

fn endpoints(
    index: &Index,
    module: &str,
    n: Node<'_>,
) -> Checked<Map<String, std::sync::Arc<millrace_model_ir::economy::EndpointIr>>> {
    use millrace_model_ir::economy::EndpointIr;

    let mut types = crate::Types::new(index);
    let mut endpoints = Map::new();

    for port in n.parts().filter(|m| matches!(m.kind(), K::Trigger | K::EventOutput)) {
        let target = port.child(K::Type).unwrap_or(port);
        let reference = target.child(K::Path).ok_or_else(|| issue(target, E::TypeMismatch))?;

        let event = index
            .resolve(module, &path(reference))
            .ok_or_else(|| issue(reference, E::Unknown))?;

        let decl = index
            .node(&event)
            .filter(|n| n.kind() == K::Event)
            .ok_or_else(|| issue(reference, E::TypeMismatch))?;

        if target.parts().count() != 1 && target.kind() == K::Type {
            return Err(issue(target, E::TypeMismatch));
        }

        let mut fields = Vec::new();

        for field in decl.parts().filter(|m| m.kind() == K::Field) {
            let ty = types.resolve(&event.module, super::type_node(field)?, &Map::new())?;

            fields.push((name(field)?.to_string(), ty));
        }

        let endpoint = EndpointIr {
            event,
            fields,
            outgoing: port.kind() == K::EventOutput,
            site: port.significant_span(),
        };

        if endpoints.insert(name(port)?.into(), std::sync::Arc::new(endpoint)).is_some() {
            return Err(issue(port, E::Duplicate));
        }
    }

    Ok(endpoints)
}

fn effect(n: Node<'_>) -> bool {
    matches!(n.kind(), K::Next | K::Check | K::Transfer)
}

pub(super) fn extra_entries(n: Node<'_>) -> usize {
    n.descendants()
        .map(|d| match d.kind() {
            K::Next | K::Posting | K::State => 1,
            K::Driver => 2,
            _ => 0,
        })
        .sum()
}

fn seconds(n: Node<'_>) -> Checked<u64> {
    let Some(t) = n.child(K::Integer) else {
        return Ok(0);
    };

    let unit = if marker(n, Token::Hours) {
        3600
    } else if marker(n, Token::Minutes) {
        60
    } else {
        1
    };

    t.text()
        .replace('_', "")
        .parse::<u64>()
        .ok()
        .and_then(|v| v.checked_mul(unit))
        .ok_or_else(|| issue(t, E::Domain))
}

fn clock(n: Node<'_>) -> Checked<u16> {
    let t = n.child(K::Clock).ok_or_else(|| issue(n, E::Missing))?;

    let (a, b) = t.text().split_once(':').ok_or_else(|| issue(t, E::Domain))?;

    let hour = a.parse::<u16>().map_err(|_| issue(t, E::Domain))?;
    let minute = b.parse::<u16>().map_err(|_| issue(t, E::Domain))?;

    if hour >= 24 || minute >= 60 {
        return Err(issue(t, E::Domain));
    }

    Ok(hour * 60 + minute)
}

impl Binding {
    pub(super) fn check_scope(&mut self, n: Node<'_>, order: &[(&str, Definition<'_>)]) -> Checked<()> {
        if n.parts().filter(|d| d.kind() == K::Trigger).count() > 1 {
            return Err(issue(n, E::Duplicate));
        }

        if n.child(K::Trigger).is_none() && n.parts().any(effect) {
            return Err(issue(n, E::Missing));
        }

        let declarations: Map<_, _> = order.iter().map(|(k, d)| (*k, d.decl.kind())).collect();

        for &(key, ref d) in order {
            let kind = d.decl.kind();

            for dependency in references(d.value).chain(references(d.decl)) {
                if let Some(&target) = declarations.get(dependency)
                    && (kind == K::State && !matches!(target, K::State | K::ParameterPort | K::Constant)
                        || kind == K::Driver && !matches!(target, K::ParameterPort | K::Constant))
                {
                    return Err(issue(d.value, E::Inaccessible));
                }

                if self.payload.contains(dependency) {
                    self.payload.insert(key.into());
                }
            }

            if kind == K::Trigger {
                self.payload.insert(key.into());
            }

            if kind == K::Output && self.payload.contains(key) {
                return Err(issue(d.decl, E::Inaccessible));
            }
        }

        for x in n.parts().filter(|d| matches!(d.kind(), K::Schedule | K::Guard | K::Contract)) {
            if references(x).any(|k| self.payload.contains(k)) {
                return Err(issue(x, E::Inaccessible));
            }
        }

        Ok(())
    }

    pub(super) fn port<'a>(
        &mut self,
        b: &mut Builder<'_, 'a>,
        decl: Node<'a>,
        ty: Option<T>,
        ir: &mut Routines,
    ) -> Checked<()> {
        let first = ir.ports.len();
        let symbol = || decl.child(K::Path).map(path).ok_or_else(|| issue(decl, E::Missing));

        let role = match decl.kind() {
            K::Trigger => {
                let id = b
                    .world
                    .types
                    .index
                    .resolve(&b.inst.symbol.module, &symbol()?)
                    .ok_or_else(|| issue(decl, E::Unknown))?;

                if b.world.types.index.node(&id).is_none_or(|d| d.kind() != K::Event) {
                    return Err(issue(decl, E::TypeMismatch));
                }

                Role::Trigger(id.qualified())
            }
            K::Observation => Role::Observation {
                source: decl.child(K::Path).map(path),
                delay: seconds(decl)?,
            },
            K::Driver => {
                if symbol()? != "UniformOpen" {
                    return Err(issue(decl, E::Unknown));
                }

                Role::UniformOpen
            }
            K::State => Role::State,
            K::ParameterPort => Role::Parameter,
            _ => Role::Input,
        };

        let ty = match &role {
            Role::Trigger(key) => T::Nominal(key.as_str().into(), Default::default()),
            Role::UniformOpen => T::number(Domain::Real),
            _ => ty.ok_or_else(|| issue(decl, E::Missing))?,
        };

        let mut fields = vec![];
        let v = boundary(b, decl, &ty, ir, &mut fields, 0)?;

        if let Some(t) = decl.child(K::Type) {
            b.quantity(t, v)?;
        }

        b.f.result = ty.clone();
        b.push(decl, Action::Return(v));

        self.ports.push(BoundaryIr {
            name: name(decl)?.into(),
            role,
            ty,
            first,
            width: ir.ports.len() - first,
            fields,
            site: decl.significant_span(),
        });

        Ok(())
    }

    pub(super) fn effects<'a>(
        &mut self,
        world: &mut World<'a>,
        scope: &Instance<'a>,
        members: &MemberScope,
        ir: &mut Routines,
    ) -> Checked<()> {
        let mut expression = |n: Node<'a>, expected: Option<&T>| {
            let mut b = Builder::definition(world, scope, members, "<demand>");
            let e = expr(n)?;

            let slot = if let Some(t) = expected {
                b.expect(e, t)?
            } else {
                b.value(e, None)?
            };

            b.f.result = b.ty(slot).clone();
            b.push(e, Action::Return(slot));

            let id = ir.entries.len();

            ir.entries.push(b.f);

            Ok::<_, millrace_diagnostics::Issue>(id)
        };

        let definitions: Map<_, _> = scope
            .source
            .parts()
            .filter(|n| !effect(*n))
            .filter_map(|n| Some((n.name()?.text(), n)))
            .collect();

        for (i, p) in self.ports.iter().enumerate() {
            let d = definitions[p.name.as_str()];

            let entries = match p.role {
                Role::State => vec![expression(d, Some(&p.ty))?],
                Role::UniformOpen => {
                    let list = d.child(K::Arguments).ok_or_else(|| issue(d, E::Missing))?;
                    let params: Vec<_> = args(list).collect();

                    if params.len() != 2 || params.iter().any(|a| a.name().is_some()) {
                        return Err(issue(d, E::InvalidCall));
                    }

                    params.into_iter().map(|a| expression(a, Some(&p.ty))).collect::<Checked<_>>()?
                }
                _ => continue,
            };

            self.initial.push((i, entries));
        }

        for block in std::iter::once(scope.source).chain(scope.source.parts().filter(|n| n.kind() == K::Schedule)) {
            let mut handler = HandlerIr::default();

            if block.kind() == K::Schedule {
                handler.minute = Some(clock(block)?);
            }

            let mut writes = BTreeSet::new();

            for d in block.parts().filter(|d| effect(*d)) {
                let offset = handler.entries.len();

                handler.effects.push(match d.kind() {
                    K::Check => {
                        let key = path(d.child(K::Path).ok_or_else(|| issue(d, E::Missing))?);

                        let (entry, ty) = members.get(&key).ok_or_else(|| issue(d, E::Missing))?;

                        if !matches!(definitions[key.as_str()].kind(), K::Output | K::Definition) || ty != &T::Bool {
                            return Err(issue(d, E::TypeMismatch));
                        }

                        if handler.minute.is_some() && self.payload.contains(&key) {
                            return Err(issue(d, E::Inaccessible));
                        }

                        handler.entries.push(*entry);

                        ProposalIr::Check(offset)
                    }
                    K::Next => {
                        let key = name(d)?;

                        let p = self
                            .ports
                            .iter()
                            .find(|p| p.name == key && matches!(p.role, Role::State))
                            .ok_or_else(|| issue(d, E::Inaccessible))?;

                        if !writes.insert(key) {
                            return Err(issue(d, E::Duplicate));
                        }

                        handler.entries.push(expression(d, Some(&p.ty))?);

                        ProposalIr::Next(key.into(), offset)
                    }
                    K::Transfer => {
                        let mut labels = Map::new();

                        for arg in d.parts().filter(|n| n.kind() == K::Posting) {
                            let label = if marker(arg, Token::From) {
                                "from"
                            } else {
                                name(arg)?
                            };

                            if labels.insert(label, handler.entries.len()).is_some() {
                                return Err(issue(arg, E::Duplicate));
                            }

                            handler.entries.push(expression(arg, None)?);
                        }

                        let get = |key| labels.get(key).copied().ok_or_else(|| issue(d, E::InvalidCall));

                        if labels.len() != 3 {
                            return Err(issue(d, E::InvalidCall));
                        }

                        ProposalIr::Transfer {
                            from: get("from")?,
                            to: get("to")?,
                            amount: get("amount")?,
                        }
                    }
                    _ => unreachable!(),
                });
            }

            self.handlers.push(handler);
        }

        for h in &self.handlers {
            for p in &h.effects {
                if let ProposalIr::Transfer { from, to, amount } = *p {
                    let ty = |i: usize| &ir.entries[h.entries[i]].result;
                    let valid = millrace_type_checker::dynamics::compatible_transfer(ty(from), ty(to), ty(amount));

                    if !valid {
                        return Err(issue(scope.source, E::TypeMismatch));
                    }
                }
            }
        }

        Ok(())
    }
}

fn boundary<'a>(
    b: &mut Builder<'_, 'a>,
    n: Node<'a>,
    ty: &T,
    ir: &mut Routines,
    fields: &mut Vec<T>,
    depth: usize,
) -> Checked<usize> {
    if depth > 64 {
        return Err(issue(n, E::DepthLimit));
    }

    if let T::Nominal(k, _) = ty
        && k.as_ref() != "std.finance.Account"
    {
        let (inst, inner) = b.fields(ty, n)?;

        if !matches!(inst.source.kind(), K::Event | K::Nominal) || inst.source.child(K::Contract).is_some() {
            return Err(issue(n, E::Unsupported));
        }

        let mut slots = vec![];

        for (_, t, _) in inner {
            slots.push(boundary(b, n, &t, ir, fields, depth + 1)?);
        }

        return Ok(b.emit(n, ty.clone(), Op::Record(slots.into())));
    }

    let port = ir.ports.len();

    fields.push(ty.clone());

    if matches!(ty, T::Nominal(..)) {
        ir.ports.push(T::number(Domain::Int));

        let slot = b.emit(n, T::number(Domain::Int), Op::Port(port));

        Ok(b.emit(n, ty.clone(), Op::Record(Box::new([slot]))))
    } else {
        ir.ports.push(ty.clone());

        Ok(b.emit(n, ty.clone(), Op::Port(port)))
    }
}
