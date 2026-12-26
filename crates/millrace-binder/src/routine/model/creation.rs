//! Bind fixed expressions together, so all installations of a type share
//! one routine graph. No resource handle exists during this computation.
use super::{
    Action, Builder, Checked, E, Index, Instance, K, Map, Node, Routines, Symbol, T, Target, World, bind_inner, expr,
    issue, name, type_node,
};
use crate::{Types, index::path, routine::args};
use millrace_model_ir::economy::{ActorIr, Argument, CreationIr, OwnerIr, PopulationIr, ResourceIr, RoleIr};
use millrace_symbols::{Domain, Measure, MemberScope};

#[derive(Default)]
pub(super) struct Demands<'a> {
    pub(super) expressions: Vec<(Node<'a>, T)>,
    pub(super) defaults: Map<String, usize>,
    entries: Vec<usize>,
}

impl<'a> Demands<'a> {
    fn push(&mut self, n: Node<'a>, ty: T) -> usize {
        let slot = self.expressions.len();

        self.expressions.push((n, ty));

        slot
    }

    pub(super) fn bind(
        &mut self,
        world: &mut World<'a>,
        scope: &Instance<'a>,
        members: &MemberScope,
        ir: &mut Routines,
    ) -> Checked<()> {
        for (n, ty) in &self.expressions {
            let mut b = Builder::definition(world, scope, members, "<creation>");
            let slot = b.expect(*n, ty)?;

            b.f.result = ty.clone();
            b.push(*n, Action::Return(slot));
            self.entries.push(ir.entries.len());
            ir.entries.push(b.f);
        }

        Ok(())
    }

    fn finish(mut self, index: &'a Index, id: Symbol, n: Node<'a>) -> Checked<CreationIr> {
        let model = bind_inner(index, id, n, Target::Creation(&mut self))?;

        Ok(CreationIr {
            computation: model.computation.unwrap(),
            ports: model.ports.into_iter().map(|(k, (i, t))| (k, (i.0 as usize, t))).collect(),
            demands: self.entries,
            defaults: self.defaults,
        })
    }
}

type Supplied<'a> = Map<String, (Node<'a>, T, bool)>;

/// One resolved formal signature per referenced definition. In particular,
/// do not walk the actor body again for each singleton in a scenario.
#[derive(Default)]
struct Templates<'a>(Map<Symbol, Map<&'a str, (Node<'a>, T)>>);

impl<'a> Templates<'a> {
    fn bind(&mut self, types: &mut Types<'a>, module: &str, n: Node<'a>, kind: K) -> Checked<(Symbol, Supplied<'a>)> {
        let p = n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?;
        let id = types.index.resolve(module, &path(p)).ok_or_else(|| issue(p, E::Unknown))?;

        if let std::collections::btree_map::Entry::Vacant(slot) = self.0.entry(id.clone()) {
            let target = types
                .index
                .node(&id)
                .filter(|d| d.kind() == kind)
                .ok_or_else(|| issue(p, E::TypeMismatch))?;

            let mut ports = Map::new();

            for port in target.parts().filter(|d| matches!(d.kind(), K::Input | K::ParameterPort)) {
                let ty = types.resolve(&id.module, type_node(port)?, &Map::new())?;

                ports.insert(name(port)?, (port, ty));
            }

            slot.insert(ports);
        }

        let ports = &self.0[&id];
        let mut supplied = Map::new();

        for arg in n.child(K::Arguments).into_iter().flat_map(args) {
            let key = name(arg)?;

            let (port, ty) = ports.get(key).ok_or_else(|| issue(arg, E::Unknown))?;

            if supplied
                .insert(key.to_owned(), (expr(arg)?, ty.clone(), port.kind() == K::ParameterPort))
                .is_some()
            {
                return Err(issue(arg, E::Duplicate));
            }
        }

        for (key, (port, _)) in ports {
            if !supplied.contains_key(*key) && expr(*port).is_err() {
                return Err(issue(n, E::Missing).with_related(port.significant_span()));
            }
        }

        Ok((id, supplied))
    }
}

fn account_money(ty: &T, site: Node<'_>) -> Checked<T> {
    if let T::Nominal(id, args) = ty
        && id.as_ref() == "std.finance.Account"
        && let [T::Unit(u)] = args.as_ref()
        && u.dimension.as_ref() == "std.finance.Currency"
    {
        return Ok(T::Number(Domain::Rational, Measure::basis(u.clone())));
    }

    Err(issue(site, E::TypeMismatch))
}

// Descriptors are scoped capabilities of the imported finance provider.
// A local function or ambiguous name must never manufacture one.
fn provider_call<'a>(index: &Index, module: &str, n: Node<'a>) -> Option<(&'a str, Node<'a>)> {
    if n.kind() != K::Postfix {
        return None;
    }

    let mut parts = n.parts();
    let head = parts.next()?;
    let list = parts.next()?;

    if head.kind() != K::Identifier
        || list.kind() != K::Arguments
        || parts.next().is_some()
        || index.resolve(module, head.text()).is_some()
        || index.modules[module].ambiguous.contains(head.text())
        || index.resolve(module, "Account")?.qualified() != "std.finance.Account"
    {
        return None;
    }

    let mut inputs = args(list);
    let input = inputs.next()?;

    inputs.next().is_none().then_some((head.text(), input))
}

pub fn bind_actor<'a>(index: &'a Index, id: Symbol, d: Node<'a>) -> Checked<ActorIr> {
    if d.kind() != K::Actor {
        return Err(issue(d, E::TypeMismatch));
    }

    let mut types = Types::new(index);
    let mut templates = Templates::default();
    let mut demands = Demands::default();
    let names: std::collections::BTreeSet<_> = d.parts().filter_map(|m| m.name().map(|t| t.text())).collect();
    let mut resources = Map::new();
    let mut roles = Map::new();

    for member in d.parts().filter(|m| m.kind() == K::Resource) {
        let account = types.resolve(&id.module, type_node(member)?, &Map::new())?;
        let expected = account_money(&account, member)?;
        let call = expr(member)?;

        let Some(("account", arg)) = provider_call(index, &id.module, call).filter(|(k, _)| !names.contains(k)) else {
            return Err(issue(call, E::InvalidCall));
        };

        if name(arg)? != "opening" {
            return Err(issue(arg, E::InvalidCall));
        }

        let opening = demands.push(expr(arg)?, expected);

        resources.insert(
            name(member)?.into(),
            ResourceIr { account, opening, site: member.significant_span() },
        );
    }

    for member in d.parts().filter(|m| m.kind() == K::Role) {
        let (mechanism, supplied) = templates.bind(&mut types, &id.module, member, K::Mechanism)?;

        let mut arguments = Map::new();

        for (key, (e, ty, parameter)) in supplied {
            let atom = |n: Node<'_>| n.kind() == K::Postfix && n.parts().count() == 1 && n.name().is_some();

            let value = if atom(e)
                && let Some(r) = resources.get(name(e)?)
            {
                if r.account != ty {
                    return Err(issue(e, E::TypeMismatch));
                }

                Argument::Handle(name(e)?.into())
            } else if let Some((op @ ("posted" | "available"), arg)) =
                provider_call(index, &id.module, e).filter(|(k, _)| !names.contains(k))
            {
                let v = expr(arg)?;

                if parameter || arg.name().is_some() || !atom(v) {
                    return Err(issue(arg, E::InvalidCall));
                }

                let resource = name(v)?;
                let r = resources.get(resource).ok_or_else(|| issue(v, E::Unknown))?;

                if account_money(&r.account, v)? != ty {
                    return Err(issue(v, E::TypeMismatch));
                }

                if op == "posted" {
                    Argument::Posted(resource.into())
                } else {
                    Argument::Available(resource.into())
                }
            } else {
                Argument::Fixed(demands.push(e, ty))
            };

            arguments.insert(key, (value, e.significant_span()));
        }

        roles.insert(
            name(member)?.into(),
            RoleIr {
                mechanism,
                arguments,
                site: member.significant_span(),
            },
        );
    }

    Ok(ActorIr {
        creation: demands.finish(index, id, d)?,
        resources,
        roles,
        site: d.significant_span(),
    })
}

pub fn bind_population<'a>(index: &'a Index, id: Symbol, d: Node<'a>) -> Checked<PopulationIr> {
    if d.kind() != K::Scenario {
        return Err(issue(d, E::TypeMismatch));
    }

    let mut types = Types::new(index);
    let mut templates = Templates::default();
    let mut demands = Demands::default();
    let mut owners = Map::new();

    for member in d.parts().filter(|m| !m.kind().token()) {
        if member.kind() != K::Owner {
            return Err(issue(member, E::Unsupported));
        }

        let (definition, supplied) = templates.bind(&mut types, &id.module, member, K::Actor)?;

        let arguments = supplied.into_iter().map(|(k, (e, t, _))| (k, demands.push(e, t))).collect();

        owners.insert(
            name(member)?.into(),
            OwnerIr {
                definition,
                arguments,
                site: member.significant_span(),
            },
        );
    }

    Ok(PopulationIr { creation: demands.finish(index, id, d)?, owners })
}
