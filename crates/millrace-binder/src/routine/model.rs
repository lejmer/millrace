//! Model members are memoised zero-argument routines in the activation.
//! Ordinary functions only see the arguments explicitly passed to them.
pub(crate) mod activation;
pub(super) mod composition;
pub(crate) mod creation;

use super::{
    Action, Builder, Checked, E, Index, Instance, K, LocalScope, Map, Node, Op, Routine, Routines, Symbol, T, V, World,
    expr, finish_world, issue, name, type_node,
};
use millrace_symbols::{MemberScope, ScalarValue};

pub(crate) type EvaluateGroup = fn(&Routines, &[usize], millrace_source::SourceSpan) -> Checked<Vec<V>>;

use millrace_core::{InputId, RootId};
use millrace_model_ir::{BoundModel, Computation};
use std::collections::BTreeSet;

impl Builder<'_, '_> {
    pub(super) fn member(&self, key: &str) -> Option<&(usize, T)> {
        if !matches!(self.inst.source.kind(), K::Model | K::Mechanism | K::Actor) {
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

// A projection's first argument list uses the child's published names.
// Later suffixes such as .bind(x = local) use the parent scope again.
// Descendants are in source order. Skip the child range only once.
fn scoped_references<'a, 'b>(n: Node<'a>, children: &'b BTreeSet<&'a str>) -> impl Iterator<Item = &'a str> + 'b
where
    'a: 'b,
{
    let mut resume = 0;

    std::iter::once(n).chain(n.descendants()).filter_map(move |p| {
        if p.kind() != K::Postfix || p.span().range().start < resume {
            return None;
        }

        let mut parts = p.parts();
        let head = parts.next()?.text();

        if children.contains(head)
            && let Some(args) = parts.next().filter(|a| a.kind() == K::Arguments)
        {
            resume = args.span().range().end;
        }

        Some(head)
    })
}

/// Keep the exact, analysable arithmetic graph when it can represent every operation.
pub(crate) fn requires_routines(index: &Index, id: &Symbol, n: Node<'_>) -> bool {
    let mut types = crate::types::Types::new(index);

    n.descendants().any(|e| match e.kind() {
        K::Sample | K::Interpret | K::DurationLiteral | K::Sequence | K::Power | K::Specialise => true,
        K::Postfix if e.parts().next().is_some_and(|p| p.token_kind() == Some(super::Token::Origin)) => true,
        // Per-demand checks must execute inside the selected branch.
        K::Definition => e.parts().any(|c| matches!(c.kind(), K::Contract | K::Guard)),
        K::Type if e.parts().any(|t| t.token_kind() == Some(super::Token::Question)) => true,
        K::Type => e.child(K::Path).is_some_and(|p| {
            matches!(crate::index::path(p).as_str(), "vector" | "matrix" | "real" | "complex")
                || index
                    .resolve(&id.module, &crate::index::path(p))
                    .and_then(|s| index.node(&s))
                    .is_some_and(|d| match d.kind() {
                        K::Nominal | K::Point | K::Enum => true,
                        K::Alias => matches!(
                            types.resolve(&id.module, e, &Default::default()),
                            Ok(T::Point(_) | T::Vector(..) | T::Matrix(..))
                        ),
                        _ => false,
                    })
        }),
        K::BlockExpression | K::Lambda | K::Match | K::Propagate => true,
        K::Postfix if e.child(K::Initializer).is_some() => true,
        K::Postfix if e.child(K::Arguments).is_some() => {
            let Some(first) = e.parts().next() else {
                return false;
            };

            let key = first.text();

            if matches!(key, "min" | "max" | "floor") {
                return false;
            }

            // A plain predicate in the arithmetic fragment retains a symbolic proof path.
            !index.resolve(&id.module, key).and_then(|s| index.node(&s)).is_some_and(|d| {
                d.kind() == K::Predicate
                    && !e.descendants().any(|p| p.kind() == K::Argument && p.name().is_some())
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

fn ordered<'a>(n: Node<'a>, dynamic: bool) -> Checked<Vec<(&'a str, Definition<'a>)>> {
    let mut defs = Map::new();
    let mut outputs = vec![];

    for d in n.parts() {
        match d.kind() {
            K::Instance
            | K::Input
            | K::Observation
            | K::ParameterPort
            | K::Sample
            | K::Premise
            | K::Definition
            | K::Constant => {
                defs.insert(name(d)?, Definition { decl: d, value: d });
            }
            K::Output => outputs.push(d),
            K::Trigger | K::Driver | K::State if dynamic => {
                defs.insert(name(d)?, Definition { decl: d, value: d });
            }
            K::Driver | K::State => return Err(issue(d, E::Unsupported)),
            K::Next if !dynamic && n.kind() == K::Model => return Err(issue(d, E::Unsupported)),
            _ => {}
        }
    }

    for out in outputs {
        let key = name(out)?;

        if expr(out).is_ok() {
            defs.insert(key, Definition { decl: out, value: out });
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

    let children = defs
        .iter()
        .filter_map(|(&k, d)| (d.decl.kind() == K::Instance).then_some(k))
        .collect();

    for (&key, d) in &defs {
        let mut count = 0usize;

        if d.decl.kind() == K::Trigger {
            ready.insert(key);
            pending.insert(key, 0);
            continue;
        }

        for dependency in scoped_references(d.value, &children).chain(
            (d.value.span() != d.decl.span())
                .then_some(d.decl)
                .into_iter()
                .flat_map(references),
        ) {
            if let Some(target) = defs.get(dependency) {
                if matches!(d.decl.kind(), K::Constant | K::ParameterPort) && target.decl.kind() != K::Constant {
                    return Err(issue(d.value, E::Inaccessible).with_related(target.decl.significant_span()));
                }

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

fn scalar(v: &V) -> Option<ScalarValue> {
    use millrace_numerics::Number as N;

    Some(match v {
        V::Bool(x) => ScalarValue::Boolean(*x),
        V::Num(N::Int(x)) => ScalarValue::Integer(*x),
        V::Num(N::Ratio(q)) => ScalarValue::Ratio {
            numerator: q.numerator(),
            denominator: q.denominator(),
        },
        _ => return None,
    })
}

fn initial(d: Node<'_>) -> bool {
    d.kind() == K::Constant || d.kind() == K::ParameterPort && expr(d).is_ok()
}

/// Bind constants and parameter defaults before model ports exist. These
/// entries share one specialisation table and one compile-time activation.
fn initializers<'a>(
    world: &mut World<'a>,
    scope: &Instance<'a>,
    order: &[(&'a str, Definition<'a>)],
    ir: &mut Routines,
    members: &mut MemberScope,
) -> Checked<Vec<&'a str>> {
    let mut keys = vec![];

    for &(key, ref d) in order {
        if !initial(d.decl) {
            continue;
        }

        let mut b = Builder::definition(world, scope, members, key);
        let annotation = type_node(d.decl)?;
        let ty = b.resolve(annotation)?;
        let e = expr(d.decl)?;
        let slot = b.expect(e, &ty)?;

        b.quantity(annotation, slot)?;
        b.f.result = ty.clone();
        b.push(e, Action::Return(slot));

        let routine = b.f;

        if d.decl.kind() == K::Constant {
            members.insert(key.into(), (ir.entries.len(), ty));
        }

        keys.push(key);
        ir.entries.push(routine);
    }

    Ok(keys)
}

fn scope<'a>(n: Node<'a>, id: Symbol) -> Instance<'a> {
    Instance {
        source: n,
        symbol: id,
        env: Map::new(),
        signature: T::Bool,
    }
}

pub(crate) fn scalar_initializers<'a>(
    index: &'a Index,
    id: Symbol,
    n: Node<'a>,
    evaluate: EvaluateGroup,
) -> Checked<Map<&'a str, ScalarValue>> {
    if !n.parts().any(initial) {
        return Ok(Map::new());
    }

    let order = ordered(n, false)?;
    let mut world = World::new(index, order.iter().filter(|(_, d)| initial(d.decl)).count());
    let mut ir = Routines::default();
    let keys = initializers(&mut world, &scope(n, id), &order, &mut ir, &mut MemberScope::new())?;
    let ir = finish_world(world, ir)?;
    let entries: Vec<_> = (0..keys.len()).collect();
    let values = evaluate(&ir, &entries, n.significant_span())?;

    keys.into_iter()
        .zip(values)
        .map(|(key, value)| Ok((key, scalar(&value).ok_or_else(|| issue(n, E::Unsupported))?)))
        .collect()
}

pub(crate) fn bind<'a>(
    index: &'a Index,
    id: Symbol,
    n: Node<'a>,
    evaluate: EvaluateGroup,
    types: Option<&mut Map<String, T>>,
) -> Checked<BoundModel> {
    bind_inner(index, id, n, Target::Pure(evaluate, types))
}

enum Target<'a, 's> {
    Creation(&'a mut creation::Demands<'s>),
    Pure(EvaluateGroup, Option<&'a mut Map<String, T>>),
    Dynamic(&'a mut activation::Binding),
}

fn bind_inner<'a>(index: &'a Index, id: Symbol, n: Node<'a>, mut target: Target<'_, 'a>) -> Checked<BoundModel> {
    let demands = match &target {
        Target::Creation(d) => d.expressions.len() + d.sample_entries,
        _ => 0,
    };

    let (mut dynamic, mut types) = match &mut target {
        Target::Dynamic(b) => (Some(&mut **b), None),
        Target::Pure(_, types) => (None, types.as_deref_mut()),
        Target::Creation(_) => (None, None),
    };

    let mut model = BoundModel::default();
    let mut data = Computation::default();
    let mut ir = Routines::default();
    let mut members = Map::new();
    let order = ordered(n, dynamic.is_some())?;

    if let Some(binding) = &mut dynamic {
        binding.check_scope(n, &order)?;
    }

    let guards: Vec<_> = n.parts().filter(|x| x.kind() == K::Guard).collect();
    let scope = scope(n, id);

    let composed = n.descendants().any(|d| {
        d.kind() == K::Sample || d.kind() == K::Postfix && d.parts().next().is_some_and(|p| p.text() == "self")
    }) || order.iter().any(|(_, d)| d.decl.kind() == K::Instance)
        || dynamic.is_some() && n.descendants().any(|d| d.kind() == K::Instance);

    let defaults = order
        .iter()
        .filter(|(_, d)| d.decl.kind() == K::ParameterPort && initial(d.decl))
        .count();

    let first = if composed {
        composition::EXTERNAL
    } else {
        demands
            + order.len()
            + guards.len()
            + 2
            + defaults
            + dynamic
                .as_ref()
                .map_or(0, |_| activation::Binding::extra_entries(index, &scope.symbol.module, n))
    };

    let mut world = World::new(index, first);

    if let Some(binding) = &mut dynamic {
        world.composition.replacements = std::mem::take(&mut binding.replacements);
    }

    let keys = initializers(&mut world, &scope, &order, &mut ir, &mut members)?;

    data.constants = members.values().map(|(i, _)| *i).collect();

    for (key, d) in order {
        if d.decl.kind() == K::Constant {
            continue;
        }

        let decl = d.decl;

        if decl.kind() == K::Instance {
            composition::install(&mut world, &scope, &mut members, &mut ir, decl, "", dynamic.as_deref_mut())?;

            continue;
        }

        let entry = ir.entries.len();
        let mut b = Builder::definition(&mut world, &scope, &members, key);

        let ty = if let Some(t) = decl.child(K::Type) {
            Some(b.resolve(t)?)
        } else if decl.kind() == K::Premise {
            Some(T::Bool)
        } else {
            None
        };

        if let Some(binding) = &mut dynamic
            && matches!(
                decl.kind(),
                K::Input | K::Observation | K::State | K::Trigger | K::ParameterPort | K::Driver
            )
        {
            binding.port(&mut b, decl, ty, &mut ir)?;
        } else if decl.kind() == K::Sample && n.kind() == K::Model {
            b.model_sample(decl, ty.ok_or_else(|| issue(decl, E::Missing))?, &mut ir, key)?;
        } else if matches!(decl.kind(), K::Input | K::Observation | K::ParameterPort | K::Sample) {
            if decl.kind() != K::Sample && decl.child(K::Path).is_some() {
                return Err(issue(decl, E::Inaccessible));
            }

            let t = ty.ok_or_else(|| issue(decl, E::Missing))?;
            let port = InputId(ir.ports.len() as u64);

            ir.ports.push(t.clone());
            data.ports.push(port);
            data.boundaries.push(entry);

            if decl.kind() == K::Observation {
                model.observations.insert(port);
            }

            model.ports.insert(key.into(), (port, t.clone()));
            model.port_sites.insert(port, decl.name().unwrap().span());

            let v = b.emit(decl, t.clone(), Op::Port(port.0 as usize));

            b.quantity(type_node(decl)?, v)?;
            b.f.result = t;
            b.push(decl, Action::Return(v));
        } else {
            let e = expr(d.value)?;

            let guard_offset = b.member_entry(decl, d.value)?;

            let read = if let Some(binding) = &mut dynamic {
                binding.account_read(&mut b, e, ty.as_ref(), &mut ir)?
            } else {
                None
            };

            let slot = if let Some(slot) = read {
                slot
            } else if let Some(t) = ty {
                b.expect(e, &t)?
            } else {
                b.value(e, None)?
            };

            if let Some(t) = decl.child(K::Type) {
                b.quantity(t, slot)?;
            }

            b.f.result = b.ty(slot).clone();

            b.member_exit(decl, d.value, slot, guard_offset)?;
            b.push(e, Action::Return(slot));

            if matches!(decl.kind(), K::Output | K::Premise) {
                let root = RootId(data.entries.len() as u64);

                data.entries.insert(root, entry);
                ir.roots.push((key.to_owned(), entry));

                if decl.kind() == K::Output {
                    model.outputs.insert(key.to_owned(), (root, b.f.result.clone()));
                } else {
                    model.premise_roots.insert(key.to_owned(), root);
                }
            }
        }

        let routine = b.f;

        world.projections.remember(entry, &routine);

        if let Some(types) = types.as_mut() {
            types.insert(key.to_owned(), routine.result.clone());
        }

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
            if post {
                "<post>"
            } else {
                "<pre>"
            },
        );

        if post {
            data.after = ir.entries.len()
        } else {
            data.before = ir.entries.len()
        }

        if post && let Some(binding) = &mut dynamic {
            binding.guards = first..first + guards.len();

            for &guard in &guards {
                let slot = b.emit(guard, T::Bool, Op::Port(ir.ports.len()));

                ir.ports.push(T::Bool);
                b.guards.push(slot);
            }
        } else {
            b.guard_base = Some(first);
        }

        b.obligations(n, post)?;

        let yes = b.emit(n, T::Bool, Op::Literal(V::Bool(true)));

        b.push(n, Action::Return(yes));
        ir.entries.push(b.f);
    }

    if let Some(binding) = &mut dynamic {
        binding.effects(&mut world, &scope, &members, &mut ir, (data.before, data.after))?;
    }

    if let Target::Creation(d) = &mut target {
        d.bind(&mut world, &scope, &members, &mut ir)?;
        d.defaults = keys.iter().enumerate().map(|(i, k)| (k.to_string(), i)).collect();
    }

    if !world.composition.replacements.is_empty() {
        return Err(issue(n, E::Unknown));
    }

    if composed {
        world.projections.install(&mut ir);
        composition::link(&mut world, &mut ir);
    }

    data.instances = std::mem::take(&mut world.composition.instances);
    data.samples = std::mem::take(&mut world.projections.samples);

    data.routines = finish_world(world, ir)?;

    if let Target::Dynamic(binding) = target {
        binding.defaults = keys.into_iter().enumerate().map(|(i, k)| (k.to_owned(), i)).collect();
    } else if let Target::Pure(evaluate, _) = target
        && defaults > 0
    {
        let defaults: Vec<_> = keys
            .into_iter()
            .enumerate()
            .filter(|(_, key)| model.ports.contains_key(*key))
            .collect();

        let entries: Vec<_> = defaults.iter().map(|(i, _)| *i).collect();
        let values = evaluate(&data.routines, &entries, n.significant_span())?;

        for ((_, key), v) in defaults.into_iter().zip(values) {
            if let Some(value) = scalar(&v) {
                model.defaults.insert(key.into(), value);
            }

            data.defaults.insert(model.ports[key].0, v);
        }
    }

    model.computation = Some(Box::new(data));

    Ok(model)
}

impl<'w, 'a> Builder<'w, 'a> {
    pub(super) fn definition(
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
                callable: false,
                name: format!("{}.{}", scope.symbol.qualified(), key).into(),
                parameters: Default::default(),
                slots: vec![],
                result: T::Bool,
                body: vec![],
            },
            scope: LocalScope::default(),
            depth: 0,
            defaults: vec![],
            known: Map::new(),
            guards: vec![],
            invariants: vec![],
            annotations: Map::new(),
            guard_base: None,
            yielding: Vec::new(),
            snapshot_reads: false,
            allow_return: false,
        }
    }
}
