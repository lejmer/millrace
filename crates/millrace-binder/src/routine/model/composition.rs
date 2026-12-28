//! Lexical model instances share the enclosing activation's memo table.
//! No instance object or lookup is needed when a population lane runs.
use super::*;
use crate::{
    index::path,
    routine::{Statement, args},
};

#[derive(Default)]
pub(in crate::routine) struct Expansion {
    active: Vec<Symbol>,
    pub(super) instances: Map<String, millrace_model_ir::ModelUse>,
    pub(super) replacements: Map<String, Symbol>,
}

// Child routines are discovered during binding. Keep global callable IDs
// disjoint from local entries until the size of the activation is known.
pub(in crate::routine) const EXTERNAL: usize = 1 << (usize::BITS - 1);

pub(super) fn link(world: &mut World<'_>, ir: &mut Routines) {
    fn visit(body: &mut [Statement], first: usize) {
        for statement in body {
            match &mut statement.action {
                Action::Set(_, Op::Literal(V::Callable(id)) | Op::Constant(id)) if *id >= EXTERNAL => {
                    *id = first + (*id - EXTERNAL);
                }
                Action::Set(_, Op::Literal(V::Callable(id))) if *id >= crate::routine::projection::BASE => {
                    *id = first - (*id - crate::routine::projection::BASE + 1);
                }
                Action::If { yes, no, .. } => {
                    visit(yes, first);
                    visit(no, first);
                }
                Action::Block { body, .. } | Action::While { body, .. } | Action::For { body, .. } => {
                    visit(body, first)
                }
                _ => {}
            }
        }
    }

    world.first = ir.entries.len();

    if !world.entries.is_empty() || world.projections.active() {
        for entry in &mut ir.entries {
            visit(&mut entry.body, world.first);
        }
    }
}

fn signature<'a>(world: &mut World<'a>, id: &Symbol, node: Node<'a>) -> Checked<Map<&'a str, (K, T)>> {
    let mut result = Map::new();

    for d in node
        .parts()
        .filter(|d| matches!(d.kind(), K::Input | K::ParameterPort | K::Observation | K::Output))
    {
        let ty = world.types.resolve(&id.module, type_node(d)?, &Map::new())?;

        result.insert(name(d)?, (d.kind(), ty));
    }

    Ok(result)
}

fn resolve<'a>(
    world: &mut World<'a>,
    parent: &Instance<'a>,
    site: Node<'a>,
    address: &str,
    entries: usize,
    local: bool,
) -> Checked<Instance<'a>> {
    let target = site.child(K::Path).ok_or_else(|| issue(site, E::Missing))?;
    let index = world.types.index;

    let original = index
        .resolve(&parent.symbol.module, &path(target))
        .ok_or_else(|| issue(target, E::Unknown))?;

    let model = |id: &Symbol| {
        index
            .node(id)
            .filter(|n| n.kind() == K::Model)
            .ok_or_else(|| issue(target, E::TypeMismatch))
    };

    let mut source = model(&original)?;

    let id = if let Some(replacement) = world.composition.replacements.remove(address) {
        let alternative = model(&replacement)?;

        if signature(world, &original, source)? != signature(world, &replacement, alternative)? {
            return Err(issue(site, E::TypeMismatch).with_related(alternative.significant_span()));
        }

        source = alternative;

        replacement
    } else {
        original
    };

    if id == parent.symbol || world.composition.active.contains(&id) {
        return Err(issue(site, E::Cycle).with_related(source.significant_span()));
    }

    let expansion = &mut world.composition;

    if expansion.active.len() >= 32 || expansion.instances.len() >= 65536 || entries > 1_000_000 {
        return Err(issue(site, E::ResourceLimit));
    }

    let instance_info = millrace_model_ir::ModelUse {
        site: site.significant_span(),
        definition: id.clone(),
        local,
        outputs: Map::new(),
    };

    if let Some(first) = expansion.instances.insert(address.to_owned(), instance_info) {
        return Err(issue(site, E::Duplicate).with_related(first.site));
    }

    expansion.active.push(id.clone());

    Ok(scope(source, id))
}

/// Parameters and initializers must never capture live ports, samples,
/// or another instance's output. Local state may read earlier initializers.
fn require_fixed(value: Node<'_>, owner: Node<'_>, members: &MemberScope, states: bool) -> Checked<()> {
    for dependency in references(value) {
        if owner.parts().any(|m| {
            name(m) == Ok(dependency)
                && (matches!(m.kind(), K::Constant | K::ParameterPort) || states && m.kind() == K::State)
        }) {
            continue;
        }

        if members.contains_key(dependency)
            || members
                .keys()
                .any(|k| k.split_once('.').is_some_and(|(head, _)| head == dependency))
        {
            return Err(issue(value, E::Inaccessible));
        }
    }

    Ok(())
}

pub(super) fn install<'a>(
    world: &mut World<'a>,
    parent: &Instance<'a>,
    visible: &mut MemberScope,
    ir: &mut Routines,
    site: Node<'a>,
    prefix: &str,
    mut dynamic: Option<&mut activation::Binding>,
) -> Checked<()> {
    let instance = name(site)?;
    let address = format!("{prefix}{instance}");

    let local = site.parent().is_some_and(|p| p.kind() == K::Effects)
        || prefix
            .strip_suffix('.')
            .is_some_and(|key| world.composition.instances.get(key).is_some_and(|p| p.local));

    let child = resolve(world, parent, site, &address, ir.entries.len(), local)?;
    let source = child.source;
    let mut members = MemberScope::new();
    let mut supplied = Map::new();

    for arg in site.child(K::Arguments).into_iter().flat_map(args) {
        let key = name(arg)?;

        if supplied.insert(key, arg).is_some() {
            return Err(issue(arg, E::Duplicate));
        }
    }

    let order = ordered(source, dynamic.is_some())?;
    let mut outputs = Vec::new();
    let qualified = format!("{address}.");

    for (key, d) in order {
        let decl = d.decl;
        let kind = decl.kind();

        if kind == K::Instance {
            install(world, &child, &mut members, ir, decl, &qualified, dynamic.as_deref_mut())?;
            continue;
        }

        let label = format!("{qualified}{key}");

        let ty = decl
            .child(K::Type)
            .map(|t| world.types.resolve(&child.symbol.module, t, &child.env))
            .transpose()?;

        let port = matches!(kind, K::Input | K::Observation | K::ParameterPort);

        let arg = if port {
            supplied.remove(key)
        } else {
            None
        };

        if kind == K::Observation && decl.child(K::Path).is_some() {
            return Err(issue(decl, E::Inaccessible));
        }

        if port && arg.is_none() && expr(decl).is_err() {
            return Err(issue(site, E::Missing).with_related(decl.significant_span()));
        }

        if matches!(kind, K::State | K::Driver) {
            require_fixed(decl, source, &members, kind == K::State)?;
        }

        if let Some(arg) = arg
            && kind == K::ParameterPort
        {
            require_fixed(arg, parent.source, visible, false)?;
        }

        let mut b = if arg.is_some() {
            Builder::definition(world, parent, visible, &label)
        } else {
            Builder::definition(world, &child, &members, &label)
        };

        let entry = ir.entries.len();

        if arg.is_some_and(|a| crate::routine::marker(a, crate::routine::Token::Wildcard)) {
            if !matches!(kind, K::ParameterPort | K::Input) {
                return Err(issue(decl, E::Inaccessible));
            }

            let t = ty.ok_or_else(|| issue(decl, E::Missing))?;

            b.f.parameters = vec![(key.into(), t.clone(), false)].into();
            b.f.callable = true;
            b.f.result = t.clone();
            b.f.slots.push(t);
            b.quantity(type_node(decl)?, 0)?;
            b.push(decl, Action::Return(0));
        } else if kind == K::Sample {
            b.model_sample(decl, ty.ok_or_else(|| issue(decl, E::Missing))?, ir, &label)?;
        } else if matches!(kind, K::State | K::Driver) {
            let binding = dynamic.as_deref_mut().ok_or_else(|| issue(site, E::Unsupported))?;
            let ordinal = binding.ports.len();

            binding.port(&mut b, decl, ty, ir)?;
            binding.ports[ordinal].name = label;
        } else {
            let e = expr(arg.unwrap_or(d.value))?;

            let guard_offset = b.member_entry(decl, d.value)?;

            let slot = if let Some(t) = ty {
                b.expect(e, &t)?
            } else if kind == K::Premise {
                b.expect(e, &T::Bool)?
            } else {
                b.value(e, None)?
            };

            if let Some(annotation) = decl.child(K::Type) {
                b.inst = child.clone();
                b.quantity(annotation, slot)?;
            }

            b.f.result = b.ty(slot).clone();

            b.member_exit(decl, d.value, slot, guard_offset)?;

            if kind == K::Output {
                outputs.push(key);
            }

            b.push(e, Action::Return(slot));
        }

        let mut routine = b.f;

        world.projections.lift(entry, &mut routine)?;
        world.projections.remember(entry, &routine);

        // A direct binding with identical type and no generated boundary
        // checks is already a memoized demand. Reuse its slot.
        if arg.is_some()
            && let [
                Statement { action: Action::Set(slot, Op::Constant(id)), .. },
                Statement { action: Action::Return(result), .. },
            ] = routine.body.as_slice()
            && slot == result
            && *id < entry
        {
            members.insert(key.to_owned(), (*id, routine.result));
        } else {
            members.insert(key.to_owned(), (entry, routine.result.clone()));
            ir.entries.push(routine);
        }

        if matches!(kind, K::State | K::Driver) {
            initialize(world, &child, &members, ir, decl, &address, dynamic.as_deref_mut().unwrap())?;
        }
    }

    if let Some((_, arg)) = supplied.into_iter().next() {
        return Err(issue(arg, E::Unknown));
    }

    let contracts = source.parts().any(|n| matches!(n.kind(), K::Contract | K::Guard));

    for key in outputs {
        let (mut entry, t) = members[key].clone();

        if contracts {
            let mut b = Builder::definition(world, &child, &members, &format!("{address}.<read>.{key}"));

            b.obligations(source, false)?;

            let slot = b.emit(site, t.clone(), Op::Constant(entry));

            b.obligations(source, true)?;
            b.f.result = t.clone();
            b.push(site, Action::Return(slot));
            entry = ir.entries.len();

            let mut routine = b.f;

            world.projections.lift(entry, &mut routine)?;
            ir.entries.push(routine);
        }

        world
            .composition
            .instances
            .get_mut(&address)
            .unwrap()
            .outputs
            .insert(key.to_owned(), entry);

        visible.insert(format!("{instance}.{key}"), (entry, t));
    }

    transitions(world, &child, &members, ir, &address, dynamic)?;
    world.composition.active.pop();

    Ok(())
}

fn transitions<'a>(
    world: &mut World<'a>,
    child: &Instance<'a>,
    members: &MemberScope,
    ir: &mut Routines,
    address: &str,
    mut dynamic: Option<&mut activation::Binding>,
) -> Checked<()> {
    // Only the enclosing handler can request a transition. All equations
    // read committed values and become proposals in that same transaction.
    let mut writes = BTreeSet::new();

    for next in child.source.parts().filter(|d| d.kind() == K::Next) {
        let binding = dynamic.as_deref_mut().ok_or_else(|| issue(next, E::Unsupported))?;
        let key = name(next)?;

        if !writes.insert(key) {
            return Err(issue(next, E::Duplicate));
        }

        let state = format!("{address}.{key}");

        let port = binding
            .ports
            .iter()
            .find(|p| p.name == state && matches!(p.role, millrace_model_ir::dynamics::Role::State))
            .ok_or_else(|| issue(next, E::Inaccessible))?;

        let mut b = Builder::definition(world, child, members, &format!("{address}.<next>.{key}"));

        b.obligations(child.source, false)?;

        let slot = b.expect(expr(next)?, &port.ty)?;

        b.f.result = port.ty.clone();
        b.obligations(child.source, true)?;
        b.push(next, Action::Return(slot));

        binding
            .updates
            .entry(address.split('.').next().unwrap().into())
            .or_default()
            .push((state, ir.entries.len()));

        ir.entries.push(b.f);
    }

    Ok(())
}

fn initialize<'a>(
    world: &mut World<'a>,
    child: &Instance<'a>,
    members: &MemberScope,
    ir: &mut Routines,
    decl: Node<'a>,
    address: &str,
    binding: &mut activation::Binding,
) -> Checked<()> {
    let ordinal = binding.ports.len() - 1;
    let mut initial = vec![];

    let values = if decl.kind() == K::Driver {
        let args: Vec<_> = decl.child(K::Arguments).into_iter().flat_map(args).collect();

        if args.len() != 2 || args.iter().any(|a| a.name().is_some()) {
            return Err(issue(decl, E::InvalidCall));
        }

        args
    } else {
        vec![decl]
    };

    for value in values {
        let mut init = Builder::definition(world, child, members, &format!("{address}.<initial>"));
        let t = &binding.ports[ordinal].ty;
        let slot = init.expect(expr(value)?, t)?;

        init.f.result = t.clone();
        init.push(value, Action::Return(slot));
        initial.push(ir.entries.len());
        ir.entries.push(init.f);
    }

    binding.initial.push((ordinal, initial));

    Ok(())
}
