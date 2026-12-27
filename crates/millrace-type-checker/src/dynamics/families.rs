//! Check dimensions and columns before assigning any physical slots.
use super::*;
use millrace_model_ir::economy::FamiliesIr;
use millrace_symbols::dynamics::Value;

pub fn validate(s: &ScenarioIr, f: &FamiliesIr) -> Result<(), Fault> {
    require(
        s.network.is_none()
            && s.processes.is_empty()
            && s.drivers.is_empty()
            && s.claims.is_empty()
            && s.calendars.is_empty()
            && s.market.quotes.is_empty()
            && s.market.venues.len() == s.market.institutions.books.len()
            && s.market.problems.is_empty()
            && s.accounts.iter().all(|a| a.delegates.is_empty()),
        Fault::Incompatible,
    )?;

    // A book has one operator and one ordered publication route per
    // subscriber. Only the order side of this interface is replicated.
    let scalar = |i| !f.domains.contains_key(&i);

    for i in &s.market.instruments {
        require(scalar(i.issuer) && i.price_feed.is_none(), Fault::Incompatible)?;
    }

    for p in &s.market.positions {
        require(p.report.is_none() && p.fill.is_none(), Fault::Incompatible)?;
    }

    for v in &s.market.venues {
        require(scalar(v.operator), Fault::Incompatible)?;
    }

    for b in &s.market.institutions.books {
        for &(route, _) in &b.tape {
            require(scalar(get(&s.routes, route)?.recipient), Fault::Incompatible)?;
        }
    }

    // A standing offer or a credit agreement names particular legal
    // parties. Reject population templates even if they have one member.
    let services = &s.market.institutions;
    let singleton = |account| require(scalar(get(&s.accounts, account)?.owner), Fault::Incompatible);

    for desk in &services.desks {
        singleton(desk.lender)?;
        singleton(get(&services.mandates, desk.borrower)?.account)?;
    }

    for shop in &services.shops {
        singleton(shop.worker)?;
        singleton(get(&services.mandates, shop.producer)?.account)?;
        singleton(get(&s.market.positions, shop.position)?.account)?;
    }

    let mut total = 0u64;

    for (&actor, d) in &f.domains {
        get(&s.actors, actor)?;
        total += d.count as u64;

        require(
            d.count > 0 && total <= millrace_model_ir::economy::MAX_MEMBERS,
            Fault::Exhausted,
        )?;

        require(
            d.keys.is_empty() || d.keys.len() == d.count as usize && d.keys.windows(2).all(|p| p[0] < p[1]),
            Fault::Duplicate,
        )?;
    }

    let width = |owner| f.domains.get(&owner).map_or(1, |d| d.count as usize);
    let aligned = |a, b| a == b || !f.domains.contains_key(&a) || !f.domains.contains_key(&b);

    let check_handle = |owner, v| {
        if let Value::Account(i) = v {
            let other = get(&s.accounts, i)?.owner;

            require(owner == other || !f.domains.contains_key(&other), Fault::Access)
        } else {
            Ok(())
        }
    };

    for st in &s.state {
        check_handle(st.owner, st.initial)?
    }

    for (&i, col) in &f.openings {
        let a = get(&s.accounts, i)?;

        require(
            col.len() == width(a.owner) && col.first() == Some(&a.opening) && col.iter().all(|&n| n >= 0),
            Fault::Balance,
        )?;
    }

    for (&i, col) in &f.states {
        let st = get(&s.state, i)?;

        require(
            col.len() == width(st.owner)
                && col.first() == Some(&st.initial)
                && col
                    .iter()
                    .all(|v| !matches!(v, Value::Account(_)) && v.kind(&[]) == st.initial.kind(&[])),
            Fault::Type,
        )?;
    }

    let mut checked = BTreeSet::new();

    for r in &s.routes {
        require(aligned(r.source, r.recipient), Fault::Access)?;

        for action in &r.actions {
            use millrace_expression_ir::market::MarketOpIr;
            use millrace_symbols::institutions::Endpoint;

            if let EffectIr::Market(MarketOpIr::Invoke { endpoint, .. }) = action.effect
                && endpoint.singleton_service()
            {
                require(scalar(r.source) && scalar(r.recipient), Fault::Incompatible)?;
                continue;
            }

            if matches!(
                action.effect,
                EffectIr::Market(
                    MarketOpIr::Invoke {
                        endpoint: Endpoint::Ioc(_) | Endpoint::ReplacePair(_),
                        ..
                    } | MarketOpIr::Clear { .. }
                )
            ) {
                continue;
            }

            require(
                !matches!(
                    action.effect,
                    EffectIr::Cancel(_) | EffectIr::Market(_) | EffectIr::Transfer { notice: Some(_), .. }
                ),
                Fault::Incompatible,
            )?;
        }

        if let Some(call) = &r.call {
            for (i, (kind, read)) in call.inputs.iter().enumerate() {
                if let Some(ReadIr::Literal(v)) = read {
                    check_handle(r.recipient, *v)?
                }

                let key = (call.kernel, i);

                if let Some(&column) = f.parameters.get(&key) {
                    let col = f.columns.get(column).ok_or(Fault::Missing)?;

                    require(
                        col.len() == width(r.recipient)
                            && matches!(read,Some(ReadIr::Literal(v)) if Some(v)==col.first()),
                        Fault::Type,
                    )?;

                    if checked.insert(key) {
                        require(col.iter().all(|v| v.kind(&[]) == Some(*kind)), Fault::Type)?
                    }
                }
            }
        }
    }

    require(checked.len() == f.parameters.len(), Fault::Missing)?;

    let mut targeted = 0;

    for e in &s.events {
        let r = get(&s.routes, e.route)?;

        require(r.source == r.recipient, Fault::Access)?;

        if let Some(&lane) = f.ingress.get(&e.id) {
            targeted += 1;
            require((lane as usize) < width(r.recipient), Fault::Missing)?;
        }

        for v in e.fields.iter() {
            check_handle(r.recipient, v)?
        }
    }

    require(targeted == f.ingress.len(), Fault::Missing)
}
