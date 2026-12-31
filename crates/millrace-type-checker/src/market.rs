//! Check provider capabilities, rule tables and every use before execution lowering.
use crate::dynamics::{get, read, require};
use millrace_diagnostics::dynamics::Fault;
use millrace_expression_ir::{dynamics::EffectIr, market::MarketOpIr};
use millrace_model_ir::dynamics::{RouteIr, ScenarioIr};
use millrace_symbols::{
    Measure,
    dynamics::Kind,
    market::{Instrument, JointProblem, ResourceChange, Selection, Service},
};
use std::collections::BTreeSet;

pub(super) fn instrument_basis(m: &Measure, power: i64, units: &[String]) -> Result<u32, Fault> {
    let (b, _) =
        m.0.iter()
            .find(|(b, p)| {
                b.dimension.as_ref() == millrace_symbols::known::names::INSTRUMENT && p.as_integer() == Some(power)
            })
            .ok_or(Fault::Type)?;

    units
        .iter()
        .position(|u| u.as_str() == b.identity.as_ref())
        .map(|i| i as u32)
        .ok_or(Fault::Missing)
}

fn price(i: &Instrument) -> Kind {
    Kind::Price { asset: i.asset, unit: i.unit }
}

mod institutions;
mod units;

fn validate_problem(p: &JointProblem) -> Result<(), Fault> {
    require(
        !p.variables.is_empty() && !p.constraints.is_empty() && p.budget > 0,
        Fault::Incompatible,
    )?;

    let mut names = BTreeSet::new();

    for v in &p.variables {
        require(!matches!(v.unit, Kind::Price { .. }) || v.lower > 0, Fault::Instrument)?;

        require(
            !v.name.is_empty()
                && names.insert(&v.name)
                && matches!(v.unit, Kind::Int | Kind::Money(_) | Kind::Price { .. } | Kind::Shares(_))
                && v.step > 0
                && v.lower <= v.upper
                && (i128::from(v.upper) - i128::from(v.lower)) % i128::from(v.step) == 0,
            Fault::Type,
        )?;
    }

    for c in &p.constraints {
        let mut used = BTreeSet::new();

        require(
            !c.terms.is_empty()
                && c.terms
                    .iter()
                    .all(|&(i, k)| k != 0 && (i as usize) < p.variables.len() && used.insert(i)),
            Fault::Type,
        )?;

        units::check_row(c, &p.variables)?;
    }

    if let Some(x) = &p.fallback {
        require(
            p.selection == Selection::Any && millrace_numerics::market::feasible(p, x),
            Fault::NoSolution,
        )?;
    }

    Ok(())
}

pub(super) fn validate_market(s: &ScenarioIr) -> Result<(), Fault> {
    let m = &s.market;

    require(
        // These are public ticket and venue identifiers. A buy/sell
        // partition is a private index and does not consume an ID bit.
        [m.tickets.len(), m.venues.len()]
            .into_iter()
            .all(|n| u32::try_from(n.saturating_sub(1)).is_ok()),
        Fault::Exhausted,
    )?;

    if let Some(p) = &m.provider {
        require(
            p.name == millrace_symbols::known::names::ACCOUNT && p.version == 1 && p.issues.len() == s.accounts.len(),
            Fault::Provider,
        )?;

        let mut serials = BTreeSet::new();

        for (g, a) in p.issues.iter().zip(&s.accounts) {
            require(
                g.scope == p.scope
                    && g.from < g.until
                    && g.owner == a.owner
                    && g.unit == a.unit
                    && serials.insert(g.serial),
                Fault::Provider,
            )?;
        }

        for c in s.claims.iter().filter(|c| !c.loan) {
            require(
                p.issues[c.from as usize].live(s.start) && p.issues[c.to as usize].live(s.start),
                Fault::Provider,
            )?;
        }

        for state in &s.state {
            if let millrace_symbols::dynamics::Value::Account(i) = state.initial {
                require(p.issues[i as usize].live(s.start), Fault::Provider)?
            }
        }
    } else {
        require(
            s.accounts.is_empty() && s.routes.iter().all(|r| !r.fields.iter().any(|k| matches!(k, Kind::Account(_)))),
            Fault::Provider,
        )?
    }

    let mut assets = BTreeSet::new();

    for i in &m.instruments {
        get(&s.actors, i.issuer)?;

        require(
            assets.insert(i.asset) && i.increment > 0 && i.multiplier > 0 && i.mark >= 0,
            Fault::Instrument,
        )?;

        if let Some(r) = i.price_feed {
            require(get(&s.routes, r)?.fields == [price(i)], Fault::Type)?;
        }
    }

    let mut notices = BTreeSet::new();
    let mut supply = vec![0i64; m.instruments.len()];

    for p in &m.positions {
        let i = get(&m.instruments, p.instrument)?;

        require(
            get(&s.accounts, p.account)?.unit == i.unit && p.opening >= 0 && p.opening % i.increment == 0,
            Fault::Instrument,
        )?;

        let total = &mut supply[p.instrument as usize];

        *total = total.checked_add(p.opening).ok_or(Fault::Balance)?;

        for r in [p.fill, p.report].into_iter().flatten() {
            require(notices.insert(r), Fault::Conflict)?;

            let route = get(&s.routes, r)?;

            require(
                !route.ordered
                    && route.recipient == s.accounts[p.account as usize].owner
                    && route.fields == [Kind::Int, Kind::Bool, Kind::Money(i.unit)],
                Fault::Access,
            )?;
        }
    }

    institutions::validate(s, &mut notices)?;

    // A user-authored event must never impersonate a fill or a posting.
    require(
        !s.events.iter().any(|e| notices.contains(&e.route))
            && !s
                .routes
                .iter()
                .flat_map(|r| &r.actions)
                .any(|a| matches!(a.effect, EffectIr::Send { route, .. } if notices.contains(&route))),
        Fault::Access,
    )?;

    for q in &m.quotes {
        let a = get(&s.accounts, q.base_account)?;
        let b = get(&s.accounts, q.terms_account)?;

        require(
            q.base != q.terms
                && a.unit == q.base
                && b.unit == q.terms
                && a.owner == q.dealer
                && b.owner == q.dealer
                && q.numerator > 0
                && q.denominator > 0
                && q.increment > 0
                && q.from < q.until,
            Fault::Quote,
        )?;
    }

    for p in &m.problems {
        get(&s.actors, p.owner)?;

        validate_problem(p)?
    }

    let mut auctions = BTreeSet::new();
    let mut routes = BTreeSet::new();

    for (id, v) in m.venues.iter().enumerate() {
        let i = get(&m.instruments, v.instrument)?;

        require(i.price_feed.is_none(), Fault::PriceSource)?;

        let a = get(&s.accounts, v.fee_account)?;

        require(a.owner == v.operator && a.unit == i.unit, Fault::Access)?;

        require(
            v.tick > 0 && v.lot > 0 && v.lot % i.increment == 0 && v.fee_per_lot >= 0 && v.collateral_per_lot >= 0,
            Fault::Instrument,
        )?;

        require(
            !v.sessions.is_empty()
                && v.sessions.iter().all(|&(l, h)| l < h)
                && v.sessions.windows(2).all(|w| w[0].1 <= w[1].0),
            Fault::Calendar,
        )?;

        let r = get(&s.routes, v.clearing_route)?;

        require(
            routes.insert(v.clearing_route)
                && r.recipient == v.operator
                && r.source == v.operator
                && !r.ordered
                && r.fields.is_empty()
                && r.actions.iter().any(|a| {
                    a.when.is_none()
                        && matches!(a.effect, EffectIr::Market(MarketOpIr::Clear { venue }) if venue as usize == id)
                }),
            Fault::Access,
        )?;

        if let Some(j) = v.auction {
            let p = get(&m.problems, j)?;

            require(
                auctions.insert(j)
                    && p.owner == v.operator
                    && p.variables.len() >= 2
                    && p.variables[0].unit == price(i)
                    && p.variables[1].unit == Kind::Shares(i.asset),
                Fault::Type,
            )?;
        }
    }

    for t in &m.tickets {
        let v = get(&m.venues, t.venue)?;
        let p = get(&m.positions, t.position)?;

        require(v.instrument == p.instrument, Fault::Instrument)?;

        for r in [p.fill, p.report].into_iter().flatten() {
            require(get(&s.routes, r)?.source == v.operator, Fault::Access)?
        }
    }

    Ok(())
}

pub(super) fn check_operation(s: &ScenarioIr, r: &RouteIr, op: MarketOpIr) -> Result<(), Fault> {
    let m = &s.market;
    let account = |a| get(&s.accounts, a);
    let pos = |i| get(&m.positions, i);
    let check = |x, k| require(read(s, r, x)? == k, Fault::Type);
    let owner = |i| require(r.recipient == i, Fault::Access);

    match op {
        MarketOpIr::Invoke { endpoint, .. } => institutions::check(s, r, endpoint),
        MarketOpIr::Supply { position, change, quantity } => {
            let p = pos(position)?;
            let i = &m.instruments[p.instrument as usize];

            owner(if change == ResourceChange::Issue {
                i.issuer
            } else {
                account(p.account)?.owner
            })?;

            check(quantity, Kind::Shares(i.asset))
        }
        MarketOpIr::Move { from, to, quantity } => {
            let p = pos(from)?;

            require(from != to && p.instrument == pos(to)?.instrument, Fault::Instrument)?;
            owner(account(p.account)?.owner)?;

            check(quantity, Kind::Shares(m.instruments[p.instrument as usize].asset))
        }
        MarketOpIr::Mark { instrument, price: x } => {
            let i = get(&m.instruments, instrument)?;

            owner(i.issuer)?;

            check(x, price(i))
        }
        MarketOpIr::Service { claim, operation, amount } => {
            let c = get(&s.claims, claim)?;

            require(c.loan, Fault::ContractState)?;

            if matches!(operation, Service::Repay | Service::Recover) {
                owner(account(c.to)?.owner)?;

                check(amount.ok_or(Fault::Type)?, Kind::Money(account(c.to)?.unit))
            } else {
                owner(account(c.from)?.owner)?;

                require(amount.is_none(), Fault::Type)
            }
        }
        MarketOpIr::Convert { quote, from, to, amount } => {
            let q = get(&m.quotes, quote)?;

            owner(account(from)?.owner)?;
            owner(account(to)?.owner)?;

            require(
                q.dealer != r.recipient && account(from)?.unit == q.base && account(to)?.unit == q.terms,
                Fault::Quote,
            )?;

            check(amount, Kind::Money(q.base))
        }
        MarketOpIr::Place { ticket, quantity, limit, .. } | MarketOpIr::Amend { ticket, quantity, limit, .. } => {
            let t = get(&m.tickets, ticket)?;

            require(!m.institutions.books.iter().any(|b| b.venue == t.venue), Fault::Access)?;

            let p = pos(t.position)?;

            owner(account(p.account)?.owner)?;

            let i = &m.instruments[p.instrument as usize];

            check(quantity, Kind::Shares(i.asset))?;

            check(limit, price(i))
        }
        MarketOpIr::Withdraw { ticket } => {
            let t = get(&m.tickets, ticket)?;

            require(!m.institutions.books.iter().any(|b| b.venue == t.venue), Fault::Access)?;

            owner(account(pos(t.position)?.account)?.owner)
        }
        MarketOpIr::Solve { problem } => owner(get(&m.problems, problem)?.owner),
        MarketOpIr::Clear { venue } => owner(get(&m.venues, venue)?.operator),
    }
}
