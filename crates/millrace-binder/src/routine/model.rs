//! Model members are memoised zero-argument routines in the activation.
//! Ordinary functions only see the arguments explicitly passed to them.
use super::{
    Action, Builder, Checked, E, Index, Instance, K, LocalScope, Map, Node, Op, Routine, Routines,
    Symbol, T, Types, V, World, closed, expr, finish_world, issue, name, type_node,
};
use crate::scalar::Evaluate;
use millrace_core::{InputId, RootId};
use millrace_model_ir::{BoundModel, Computation};
use std::collections::BTreeSet;

impl Builder<'_, '_> {
    pub(super) fn member(&self, key: &str) -> Option<&(usize, T)> {
        if self.inst.source.kind() != K::Model {
            return None;
        }
        self.members?.get(key)
    }
}

fn references(n: Node<'_>) -> impl Iterator<Item = &str> {
    std::iter::once(n)
        .chain(n.descendants())
        .filter(|p| p.kind() == K::Postfix)
        .filter_map(|p| p.parts().next())
        .map(|x| x.text())
}

/// Keep the exact, analysable arithmetic graph when it can represent every operation.
pub(crate) fn requires_routines(index: &Index, id: &Symbol, n: Node<'_>) -> bool {
    n.descendants().any(|e| match e.kind() {
        K::Sequence | K::Power | K::Specialise => true,
        K::Type => e.child(K::Path).is_some_and(|p| {
            matches!(
                crate::index::path(p).as_str(),
                "vector" | "matrix" | "real" | "complex"
            ) || index
                .resolve(&id.module, &crate::index::path(p))
                .and_then(|s| index.node(&s))
                .is_some_and(|d| d.kind() == K::Nominal)
        }),
        K::Postfix if e.child(K::Arguments).is_some() => {
            let Some(first) = e.parts().next() else {
                return false;
            };
            let key = first.text();
            if matches!(key, "min" | "max" | "floor") {
                return false;
            }
            // A plain predicate in the arithmetic fragment retains a symbolic proof path.
            !index
                .resolve(&id.module, key)
                .and_then(|s| index.node(&s))
                .is_some_and(|d| {
                    d.kind() == K::Predicate
                        && !e
                            .descendants()
                            .any(|p| p.kind() == K::Argument && p.name().is_some())
                        && d.child(K::Parameters).is_some_and(|p| {
                            p.parts()
                                .filter(|x| x.kind() == K::Parameter)
                                .all(|x| super::marker(x, super::Token::Pos) && expr(x).is_err())
                        })
                })
        }
        _ => false,
    })
}
struct Definition<'a> {
    decl: Node<'a>,
    value: Node<'a>,
}

fn ordered<'a>(n: Node<'a>) -> Checked<Vec<(&'a str, Definition<'a>)>> {
    let mut defs = Map::new();
    let mut outputs = vec![];
    for d in n.parts() {
        match d.kind() {
            K::Input
            | K::Observation
            | K::ParameterPort
            | K::Premise
            | K::Definition
            | K::Constant => {
                defs.insert(name(d)?, Definition { decl: d, value: d });
            }
            K::Output => outputs.push(d),
            K::Instance | K::Driver | K::State => return Err(issue(d, E::Unsupported)),
            _ => {}
        }
    }
    for out in outputs {
        let key = name(out)?;
        if expr(out).is_ok() {
            defs.insert(
                key,
                Definition {
                    decl: out,
                    value: out,
                },
            );
        } else {
            let d = defs
                .get_mut(key)
                .filter(|d| d.decl.kind() == K::Definition)
                .ok_or_else(|| issue(out, E::Missing))?;
            d.decl = out;
        }
    }
    // Kahn's algorithm keeps independent members in lexical name order.
    let mut pending = Map::new();
    let mut users = Map::<_, Vec<_>>::new();
    let mut ready = BTreeSet::new();
    for (&key, d) in &defs {
        let mut count = 0usize;
        for dependency in references(d.value).chain(
            (d.value.span() != d.decl.span())
                .then_some(d.decl)
                .into_iter()
                .flat_map(references),
        ) {
            if defs.contains_key(dependency) {
                users.entry(dependency).or_default().push(key);
                count += 1;
            }
        }
        if count == 0 {
            ready.insert(key);
        }
        pending.insert(key, count);
    }
    let mut order = Vec::with_capacity(defs.len());
    while let Some(k) = ready.pop_first() {
        order.push((k, defs.remove(k).unwrap()));
        for user in users.remove(k).unwrap_or_default() {
            let count = pending.get_mut(user).unwrap();
            *count -= 1;
            if *count == 0 {
                ready.insert(user);
            }
        }
    }
    if let Some((_, d)) = defs.first_key_value() {
        return Err(issue(d.decl, E::Cycle));
    }
    Ok(order)
}
pub(crate) fn bind<'a>(
    index: &'a Index,
    id: Symbol,
    n: Node<'a>,
    evaluate: Evaluate,
) -> Checked<BoundModel> {
    let mut model = BoundModel::default();
    let mut data = Computation::default();
    let mut ir = Routines::default();
    let mut members = Map::new();
    let order = ordered(n)?;
    let guards: Vec<_> = n.parts().filter(|x| x.kind() == K::Guard).collect();
    let scope = Instance {
        source: n,
        symbol: id.clone(),
        env: Map::new(),
        signature: T::Bool,
    };
    let mut world = World {
        types: Types::new(index),
        first: order.len() + guards.len() + 2,
        entries: vec![],
        intern: Map::new(),
    };
    for (key, d) in order {
        let decl = d.decl;
        let entry = ir.entries.len();
        let mut b = Builder::definition(&mut world, &scope, &members, key);
        let ty = if let Some(t) = decl.child(K::Type) {
            Some(b.resolve(t)?)
        } else if decl.kind() == K::Premise {
            Some(T::Bool)
        } else {
            None
        };
        if matches!(decl.kind(), K::Input | K::Observation | K::ParameterPort) {
            if decl.child(K::Path).is_some() {
                return Err(issue(decl, E::Inaccessible));
            }
            let t = ty.ok_or_else(|| issue(decl, E::Missing))?;
            let port = InputId(ir.ports.len() as u64);
            ir.ports.push(t.clone());
            data.ports.push(port);
            data.boundaries.push(entry);
            model.ports.insert(key.into(), (port, t.clone()));
            model.port_sites.insert(port, decl.name().unwrap().span());
            if let Ok(e) = expr(decl) {
                let default = closed(index, &id.module, e, Some(&t))?;
                if !millrace_type_checker::assignable(&t, &default.entries[0].result) {
                    return Err(issue(e, E::TypeMismatch));
                }
                data.defaults
                    .insert(port, evaluate(&default, e.significant_span())?);
            }
            let v = b.emit(decl, t.clone(), Op::Port(port.0 as usize));
            b.quantity(type_node(decl)?, v)?;
            b.f.result = t;
            b.push(decl, Action::Return(v));
        } else {
            let e = expr(d.value)?;
            b.obligations(decl, false)?;
            let slot = if let Some(t) = ty {
                b.expect(e, &t)?
            } else {
                b.value(e, None)?
            };
            if let Some(t) = decl.child(K::Type) {
                b.quantity(t, slot)?;
            }
            b.f.result = b.ty(slot).clone();
            if decl.kind() == K::Output {
                b.scope.insert(
                    "result".into(),
                    millrace_symbols::LocalSymbol {
                        slot,
                        mutable: false,
                    },
                );
                b.obligations(decl, true)?;
            }
            b.push(e, Action::Return(slot));
            if matches!(decl.kind(), K::Output | K::Premise) {
                let root = RootId(data.entries.len() as u64);
                data.entries.insert(root, entry);
                ir.roots.push((key.to_owned(), entry));
                if decl.kind() == K::Output {
                    model
                        .outputs
                        .insert(key.to_owned(), (root, b.f.result.clone()));
                } else {
                    model.premise_roots.insert(key.to_owned(), root);
                }
            }
        }
        let routine = b.f;
        members.insert(key.to_owned(), (entry, routine.result.clone()));
        ir.entries.push(routine);
    }
    let first = ir.entries.len();
    for g in &guards {
        let mut b = Builder::definition(&mut world, &scope, &members, "<guard>");
        let test = b.expect(expr(*g)?, &T::Bool)?;
        b.push(*g, Action::Return(test));
        ir.entries.push(b.f);
    }
    for post in [false, true] {
        let mut b = Builder::definition(
            &mut world,
            &scope,
            &members,
            if post { "<post>" } else { "<pre>" },
        );
        if post {
            data.after = ir.entries.len()
        } else {
            data.before = ir.entries.len()
        }
        b.guard_base = Some(first);
        b.obligations(n, post)?;
        let yes = b.emit(n, T::Bool, Op::Literal(V::Bool(true)));
        b.push(n, Action::Return(yes));
        ir.entries.push(b.f);
    }
    for (name, (id, _)) in &model.ports {
        let Some(v) = data.defaults.get(id) else {
            continue;
        };
        use millrace_numerics::Number as N;
        use millrace_symbols::ScalarValue as S;
        let scalar = match v {
            V::Bool(x) => S::Boolean(*x),
            V::Num(N::Int(x)) => S::Integer(*x),
            V::Num(N::Ratio(q)) => S::Ratio {
                numerator: q.numerator(),
                denominator: q.denominator(),
            },
            _ => continue,
        };
        model.defaults.insert(name.clone(), scalar);
    }
    data.routines = finish_world(world, ir)?;
    model.computation = Some(Box::new(data));
    Ok(model)
}
impl<'w, 'a> Builder<'w, 'a> {
    fn definition(
        world: &'w mut World<'a>,
        scope: &Instance<'a>,
        members: &'w millrace_symbols::MemberScope,
        key: &str,
    ) -> Self {
        Self {
            world,
            members: Some(members),
            inst: scope.clone(),
            f: Routine {
                name: format!("{}.{}", scope.symbol.qualified(), key).into(),
                parameters: Default::default(),
                slots: vec![],
                result: T::Bool,
                body: vec![],
            },
            scope: LocalScope::default(),
            depth: 0,
            known: Map::new(),
            guards: vec![],
            invariants: vec![],
            annotations: Map::new(),
            guard_base: None,
        }
    }
}
