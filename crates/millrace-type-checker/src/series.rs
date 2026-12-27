//! Check a request against the selected physical layout, including family lanes.
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_model_ir::series::{Audience, Request, SeriesIr, Source::*};
use millrace_symbols::dynamics::{Kind, Value};
use std::collections::BTreeSet;

pub fn check(p: &DynamicPlan, ir: &SeriesIr) -> Result<Vec<Kind>, Fault> {
    if ir.period == 0 || ir.period > (1 << 62) {
        return Err(Fault::InvalidTime);
    }

    let valid = |s: &str| !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control);

    if !valid(&ir.arm) || ir.requests.is_empty() {
        return Err(Fault::Missing);
    }

    let mut names = BTreeSet::new();

    ir.requests
        .iter()
        .map(|r| {
            if !valid(&r.name) {
                return Err(Fault::Missing);
            }

            if !names.insert(&r.name) {
                return Err(Fault::Duplicate);
            }

            let k = kind(p, r)?;

            if r.expected.is_some_and(|expected| k != expected) {
                return Err(Fault::Type);
            }

            Ok(k)
        })
        .collect()
}

fn kind(p: &DynamicPlan, r: &Request) -> Result<Kind, Fault> {
    let market = &p.market;
    let services = &market.institutions;
    let account = |i: u32| p.accounts.get(i as usize).ok_or(Fault::Missing);
    let mandate = |i: u32| services.mandates.get(i as usize).ok_or(Fault::Missing);

    let shares = |i: u32| {
        market
            .instruments
            .get(i as usize)
            .map(|ins| Kind::Shares(ins.asset))
            .ok_or(Fault::Missing)
    };

    let route = |id: u32| p.route_ids.get(id as usize).map(|_| p.route(id)).ok_or(Fault::Missing);

    if let Audience::Actor(actor) = r.audience {
        let owner = match r.source {
            Balance(i) => account(i)?.owner,
            Observation { route: id, .. } | Deliveries(id) => {
                let r = route(id)?;

                if !p.history_needs[r.template as usize].archive {
                    return Err(Fault::Access);
                }

                r.recipient
            }
            _ => return Err(Fault::Access),
        };

        if actor != owner {
            return Err(Fault::Access);
        }
    }

    Ok(match r.source {
        Traffic(i) => {
            p.routes.get(i as usize).ok_or(Fault::Missing)?;

            Kind::Int
        }
        Accepted(i) | Rejected(i) | Quantity(i) | Amount(i) => {
            use millrace_expression_ir::{dynamics::EffectIr, market::MarketOpIr};
            use millrace_symbols::institutions::Endpoint::*;

            let route = p.routes.get(i as usize).ok_or(Fault::Missing)?;

            let op = route
                .actions
                .iter()
                .find_map(|a| match a.effect {
                    EffectIr::Market(MarketOpIr::Invoke { endpoint, .. }) => Some(endpoint),
                    _ => None,
                })
                .ok_or(Fault::Type)?;

            match (r.source, op) {
                (Accepted(_) | Rejected(_), _) => Kind::Int,
                (Quantity(_), Hire(_) | Purchase(_)) => route.fields[1],
                (Quantity(_), Ioc(_)) => route.fields[2],
                (Quantity(_), ReplacePair(_)) => route.fields[3],
                (Amount(_), Hire(j) | Purchase(j)) => Kind::Money(account(services.shops[j as usize].worker)?.unit),
                (Amount(_), Borrow(j) | RepayAvailable(j) | WriteOff(j) | Recover(j)) => {
                    Kind::Money(account(services.desks[j as usize].lender)?.unit)
                }
                _ => return Err(Fault::Type),
            }
        }
        Balance(i) | Paid(i) | Received(i) => Kind::Money(account(i)?.unit),
        StateMembers { template } => {
            if template as usize >= p.state.len() {
                return Err(Fault::Missing);
            }

            let f = p.families.as_ref().ok_or(Fault::Missing)?;
            let slot = f.states.range(template).next().ok_or(Fault::Missing)?;
            let k = p.state_info(slot).2.kind(&p.accounts).ok_or(Fault::Type)?;

            if matches!(k, Kind::Account(_)) {
                return Err(Fault::Access);
            }

            k
        }
        State(i) => {
            if i as usize >= p.state_len() {
                return Err(Fault::Missing);
            }

            let value = p.state_info(i).2;

            if matches!(value, Value::Account(_)) {
                return Err(Fault::Access);
            }

            value.kind(&p.accounts).ok_or(Fault::Type)?
        }
        Principal(i) => Kind::Money(account(services.desks.get(i as usize).ok_or(Fault::Missing)?.lender)?.unit),
        Supply(i) => shares(i)?,
        Position(i) => shares(market.positions.get(i as usize).ok_or(Fault::Missing)?.instrument)?,
        Sales(i) | Sold(i) => {
            let shop = services.shops.get(i as usize).ok_or(Fault::Missing)?;

            shares(market.positions[shop.position as usize].instrument)?
        }
        Traded(i) | Volume(i) => {
            let book = services.books.get(i as usize).ok_or(Fault::Missing)?;

            shares(market.venues[book.venue as usize].instrument)?
        }
        Refusals(i) => {
            account(i)?;

            Kind::Int
        }
        Deliveries(i) => {
            route(i)?;

            Kind::Int
        }
        Observation { route: id, field } => {
            let k = *route(id)?.fields.get(field as usize).ok_or(Fault::Missing)?;

            if matches!(k, Kind::Account(_)) {
                return Err(Fault::Access);
            }

            k
        }
        Members { first, count } | Distribution { first, count } | ActiveDistribution { first, count } => {
            let end = first.checked_add(count).filter(|_| count > 0).ok_or(Fault::Missing)?;

            let unit = |i| {
                let id = if matches!(r.source, ActiveDistribution { .. }) {
                    mandate(i)?.account
                } else {
                    i
                };

                Ok::<_, Fault>(account(id)?.unit)
            };

            let expected = unit(first)?;

            for i in first + 1..end {
                if unit(i)? != expected {
                    return Err(Fault::Type);
                }
            }

            Kind::Money(expected)
        }
    })
}
