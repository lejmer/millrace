//! Validate dormant wiring too. Runtime edits only change membership in
//! this closed set of checked capabilities.
use crate::dynamics::{get, read, require, require_distinct};
use millrace_diagnostics::dynamics::{Failure, Fault, LinkSite};
use millrace_expression_ir::{
    dynamics::{EffectIr, ReadIr},
    network::Response,
};
use millrace_model_ir::{dynamics::ScenarioIr, network::NetworkIr};
use millrace_symbols::{
    dynamics::{Kind, Law},
    network::{Channel, Multiplicity, Origin, Output},
};

fn additive(k: Kind) -> bool {
    matches!(k, Kind::Int | Kind::Money(_) | Kind::Shares(_))
}

fn response(s: &ScenarioIr, o: Output, policy: &Response) -> Result<(), Fault> {
    let k = o.port.kind;

    require(
        !matches!(k, Kind::Account(_)) && !matches!(o.argument, Kind::Account(_)),
        Fault::Access,
    )?;

    let valid = match policy {
        Response::Production { units_per_input } => {
            matches!(o.argument, Kind::Shares(_)) && matches!(k, Kind::Shares(_)) && *units_per_input > 0
        }
        Response::Pass => o.argument == k,
        Response::Lots { units_per_lot } => {
            o.argument == Kind::Int && matches!(k, Kind::Shares(_)) && *units_per_lot > 0
        }
        Response::Population(bands) => {
            require_distinct(bands.iter().map(|b| b.key))?;

            !bands.is_empty() && additive(o.argument) && additive(k)
        }
        Response::Threshold { below, otherwise, .. } => {
            additive(o.argument) && [below, otherwise].iter().all(|v| v.kind(&s.accounts) == Some(k))
        }
        Response::Constant(value) => value.kind(&s.accounts) == Some(k),
        Response::Lottery { probability, success, failure } => {
            (0.0..=1.0).contains(probability) && [success, failure].iter().all(|v| v.kind(&s.accounts) == Some(k))
        }
    };

    require(valid, Fault::Type)
}

pub(super) fn validate_network(s: &ScenarioIr, n: &NetworkIr) -> Result<(), Failure> {
    require(!n.subsystems.is_empty() && n.bindings.len() == n.roles.len(), Fault::Missing)?;

    for size in [
        n.subsystems.len(),
        n.roles.len(),
        n.links.len(),
        n.definitions.len(),
        s.routes.len(),
    ] {
        require(size < u32::MAX as usize, Fault::Exhausted)?;
    }

    require_distinct(n.subsystems.iter().map(|s| s.key))?;
    require_distinct(n.definitions.iter().map(|d| d.key))?;
    require_distinct(n.roles.iter().map(|r| r.key))?;
    require_distinct(n.links.iter().map(|e| e.key))?;

    for (i, c) in n.subsystems.iter().enumerate() {
        require(
            match c.parent {
                None => i == 0,
                Some(p) => (p as usize) < i,
            },
            Fault::Invariant,
        )?;
    }

    let mut policies = vec![false; n.responses.len()];

    for d in &n.definitions {
        require(d.input.is_some() || d.output.is_some(), Fault::Missing)?;

        if let Some(i) = d.input {
            require(
                i.mode != Multiplicity::Sum || additive(i.port.kind) && i.port.channel != Channel::Request,
                Fault::Type,
            )?;

            require(!matches!(i.port.kind, Kind::Account(_)), Fault::Access)?;
        }

        if let Some(o) = d.output {
            response(s, o, get(&n.responses, o.policy)?)?;
            policies[o.policy as usize] = true;
        }
    }

    require(policies.iter().all(|&used| used), Fault::Missing)?;

    // A linked input is a dedicated inbox. External deliveries, ordinary
    // sends and institutional notices must not bypass multiplicity.
    let mut reserved = vec![false; s.routes.len()];
    let mut internal = vec![false; s.routes.len()];

    for p in &s.processes {
        if let Some(g) = p.guard {
            internal[g.route as usize] = true;
        }
    }

    for p in &s.market.positions {
        for route in [p.fill, p.report].into_iter().flatten() {
            internal[route as usize] = true;
        }
    }

    for v in &s.market.venues {
        internal[v.clearing_route as usize] = true;
    }

    for r in &n.roles {
        if let Some(slot) = r.inbox {
            get(&s.routes, slot)?;
            internal[slot as usize] = true;
        }
    }

    for e in &s.events {
        reserved[e.route as usize] = true;
    }

    for r in &s.routes {
        for a in &r.actions {
            if let EffectIr::Send { route, .. } | EffectIr::Transfer { notice: Some((route, _)), .. } = a.effect {
                reserved[route as usize] = true;
                internal[route as usize] = true;
            }
        }
    }

    for (r, b) in n.roles.iter().zip(&n.bindings) {
        get(&n.subsystems, r.subsystem)?;
        get(&s.actors, r.entity)?;

        let d = get(&n.definitions, r.definition)?;

        require(
            d.input.is_some() == r.inbox.is_some() && d.output.is_some() == b.is_some(),
            Fault::Missing,
        )?;

        if let (Some(i), Some(slot)) = (d.input, r.inbox) {
            let route = get(&s.routes, slot)?;

            require(!reserved[slot as usize], Fault::Conflict)?;
            reserved[slot as usize] = true;
            require(route.recipient == r.entity && !route.ordered, Fault::Access)?;
            require(route.fields == [i.port.kind], Fault::Type)?;

            require(
                i.port.channel != Channel::Signal || route.validity.is_some(),
                Fault::InvalidTime,
            )?;

            if i.port.channel != Channel::Request {
                require(
                    !route
                        .actions
                        .iter()
                        .any(|a| matches!(a.effect, EffectIr::Transfer { .. } | EffectIr::Market(_))),
                    Fault::Access,
                )?;
            }
        }

        if let (Some(o), Some(b)) = (d.output, b) {
            let route = get(&s.routes, b.trigger)?;

            require(route.recipient == r.entity, Fault::Access)?;
            require(read(s, route, b.argument)? == o.argument, Fault::Type)?;

            if b.origin != Origin::Endogenous {
                require(
                    matches!(b.argument, ReadIr::Field(_) | ReadIr::Literal(_))
                        && r.inbox.is_none()
                        && !internal[b.trigger as usize],
                    Fault::Access,
                )?;
            }

            if let Some(index) = b.driver {
                read(s, route, ReadIr::Draw(index))?;

                require(
                    s.drivers[index as usize].law == (Law::UniformOpen { lower: 0., upper: 1. }),
                    Fault::Incompatible,
                )?;
            }

            if matches!(n.responses[o.policy as usize], Response::Lottery { .. }) {
                require(b.driver.is_some(), Fault::Unresolved)?;
            }
        }
    }

    let mut counts = vec![(0usize, 0usize); n.roles.len()];
    let mut delays = vec![None; n.roles.len()];

    for e in &n.links {
        let a = get(&n.roles, e.from)?;
        let b = get(&n.roles, e.to)?;
        let output = n.definitions[a.definition as usize].output.ok_or(Fault::Missing)?;
        let input = n.definitions[b.definition as usize].input.ok_or(Fault::Missing)?;
        let route = b.inbox.unwrap();

        if output.port != input.port {
            return Err(Failure {
                route: Some(route),
                link: Some(LinkSite { key: e.key, source: a.key, destination: b.key }),
                ..Fault::Type.into()
            });
        }

        require(s.routes[route as usize].source == a.entity, Fault::Access)?;

        if input.mode == Multiplicity::Sum {
            require(
                *delays[e.to as usize].get_or_insert(output.delay) == output.delay,
                Fault::InvalidTime,
            )?;
        }

        if e.active {
            require(a.active && b.active, Fault::Access)?;
            counts[e.from as usize].1 += 1;
            counts[e.to as usize].0 += 1;
        }
    }

    for (r, (incoming, outgoing)) in n.roles.iter().zip(counts) {
        let d = &n.definitions[r.definition as usize];

        if r.active {
            require(d.input.is_none_or(|i| i.mode.accepts(incoming)), Fault::Conflict)?;

            require(
                outgoing <= 1 || d.output.unwrap().port.channel != Channel::Request,
                Fault::Conflict,
            )?;
        }
    }

    Ok(())
}
