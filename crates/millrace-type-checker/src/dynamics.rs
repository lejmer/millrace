//! Validate all uses, including effects behind statically false guards.
mod evolution;

use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_expression_ir::dynamics::{EffectIr, Posting, ReadIr};
use millrace_model_ir::dynamics::{Resolution, RouteIr, ScenarioIr};
use millrace_symbols::dynamics::{Coupling, Delivery, DeliveryOrigin, Kind, Law, Time};
use std::collections::{BTreeMap, BTreeSet};

pub struct ValidatedScenario(
    ScenarioIr,
    Vec<millrace_core::InstanceId>,
    Vec<millrace_core::InboxId>,
    Vec<u64>,
);

/// A flat temporary suffices for batch uniqueness. Sorting a copy keeps
/// authored slots stable and releases the scratch before the next kind.
pub(super) fn require_distinct<T: Ord>(keys: impl Iterator<Item = T>) -> Result<(), Fault> {
    let mut keys: Vec<_> = keys.collect();

    keys.sort_unstable();

    require(keys.windows(2).all(|p| p[0] != p[1]), Fault::Duplicate)
}

fn stable_names<T: Ord + Copy>(
    names: impl ExactSizeIterator<Item = impl AsRef<str>>,
    wrap: impl Fn(u64) -> T,
) -> Result<Vec<T>, Fault> {
    use sha2::{Digest, Sha256};

    let mut keys = Vec::with_capacity(names.len());

    for name in names {
        require(!name.as_ref().is_empty(), Fault::Duplicate)?;

        let digest = Sha256::digest(name.as_ref().as_bytes());

        keys.push(wrap(u64::from_le_bytes(digest[..8].try_into().unwrap())));
    }

    // Reject both repeated names and collisions in a single pass.
    require_distinct(keys.iter().copied())?;

    Ok(keys)
}

impl ValidatedScenario {
    pub fn into_parts(
        self,
    ) -> (
        ScenarioIr,
        Vec<millrace_core::InstanceId>,
        Vec<millrace_core::InboxId>,
        Vec<u64>,
    ) {
        (self.0, self.1, self.2, self.3)
    }
}

pub(super) fn require(condition: bool, fault: Fault) -> Result<(), Fault> {
    condition.then_some(()).ok_or(fault)
}

pub(super) fn get<T>(items: &[T], id: u32) -> Result<&T, Fault> {
    items.get(id as usize).ok_or(Fault::Missing)
}

pub(super) fn read(s: &ScenarioIr, r: &RouteIr, x: ReadIr) -> Result<Kind, Fault> {
    let owner = r.recipient;

    Ok(match x {
        ReadIr::Literal(v) => v.kind(&s.accounts).ok_or(Fault::Type)?,
        ReadIr::Field(i) => *get(&r.fields, i)?,
        ReadIr::State(i) => {
            let st = get(&s.state, i)?;

            require(st.owner == owner, Fault::Access)?;

            st.initial.kind(&s.accounts).ok_or(Fault::Type)?
        }
        ReadIr::Inventory(i) => {
            let p = get(&s.market.positions, i)?;

            require(get(&s.accounts, p.account)?.owner == owner, Fault::Access)?;

            Kind::Shares(get(&s.market.instruments, p.instrument)?.asset)
        }
        ReadIr::Generation(i) => {
            let m = get(&s.market.institutions.mandates, i)?;

            require(get(&s.accounts, m.account)?.owner == owner, Fault::Access)?;

            Kind::Int
        }
        ReadIr::Principal(i) => {
            let d = get(&s.market.institutions.desks, i)?;
            let bank = get(&s.accounts, d.lender)?;
            let client = get(&s.market.institutions.mandates, d.borrower)?;

            require(
                bank.owner == owner || get(&s.accounts, client.account)?.owner == owner,
                Fault::Access,
            )?;

            Kind::Money(bank.unit)
        }
        ReadIr::Volume(i) => {
            let book = get(&s.market.institutions.books, i)?;
            let v = get(&s.market.venues, book.venue)?;

            require(v.operator == owner, Fault::Access)?;

            Kind::Shares(get(&s.market.instruments, v.instrument)?.asset)
        }
        ReadIr::Sold(i) => {
            let w = get(&s.market.institutions.shops, i)?;
            let p = get(&s.market.positions, w.position)?;

            require(get(&s.accounts, p.account)?.owner == owner, Fault::Access)?;

            Kind::Shares(get(&s.market.instruments, p.instrument)?.asset)
        }
        ReadIr::Outstanding(i) => {
            let c = get(&s.claims, i)?;

            require(c.loan, Fault::ContractState)?;

            let a = get(&s.accounts, c.from)?;

            require(a.owner == owner || get(&s.accounts, c.to)?.owner == owner, Fault::Access)?;

            Kind::Money(a.unit)
        }
        ReadIr::Solution { problem, variable } => {
            let p = get(&s.market.problems, problem)?;

            require(p.owner == owner, Fault::Access)?;

            get(&p.variables, variable)?.unit
        }
        ReadIr::Available(i) | ReadIr::Balance(i) => {
            let a = get(&s.accounts, i)?;

            require(a.owner == owner, Fault::Access)?;

            Kind::Money(a.unit)
        }
        ReadIr::Process(i) => {
            require(get(&s.processes, i)?.owner == owner, Fault::Access)?;

            Kind::Real
        }
        ReadIr::Draw(i) => {
            let d = get(&s.drivers, i)?;

            require(d.owner == owner, Fault::Access)?;
            require(d.law != Law::Unresolved, Fault::Unresolved)?;
            require(d.law != Law::Levy, Fault::Incompatible)?;

            Kind::Real
        }
        ReadIr::Visible { route, field }
        | ReadIr::Sample { route, field }
        | ReadIr::Accumulate { route, field, .. } => {
            let src = get(&s.routes, route)?;

            require(src.recipient == owner, Fault::Access)?;

            let k = *get(&src.fields, field)?;

            require(
                !matches!(x, ReadIr::Accumulate { .. }) || matches!(k, Kind::Int | Kind::Real | Kind::Money(_)),
                Fault::Type,
            )?;

            k
        }
        ReadIr::Present(i) | ReadIr::Absent(i) => {
            require(get(&s.routes, i)?.recipient == owner, Fault::Access)?;

            Kind::Bool
        }
        ReadIr::Result(i) => *get(&r.call.as_ref().ok_or(Fault::Missing)?.outputs, i)?,
    })
}

fn check_route(s: &ScenarioIr, r: &RouteIr) -> Result<(), Fault> {
    get(&s.actors, r.source)?;
    get(&s.actors, r.recipient)?;
    require(!r.event.is_empty() && r.validity != Some(0), Fault::InvalidTime)?;

    if let Some(call) = &r.call {
        require(call.captured <= call.outputs.len(), Fault::Type)?;

        for &(kind, x) in &call.inputs {
            if let Some(x) = x {
                require(!matches!(x, ReadIr::Result(_)) && read(s, r, x)? == kind, Fault::Type)?;
            }
        }
    }

    let mut writes = BTreeSet::new();
    let ty = |x| read(s, r, x);

    let mut edges = BTreeSet::new();

    for a in &r.actions {
        let destination = match a.effect {
            EffectIr::Send { route, .. } | EffectIr::Transfer { notice: Some((route, _)), .. } => Some(route),
            EffectIr::Observe { process, .. } | EffectIr::Jump { process, .. } => {
                get(&s.processes, process)?.guard.map(|g| g.route)
            }
            _ => None,
        };

        if let Some(to) = destination {
            require(edges.insert((to, a.key)), Fault::Duplicate)?;
        }

        if let Some(test) = a.when {
            require(ty(test)? == Kind::Bool, Fault::Type)?;
        }

        match &a.effect {
            EffectIr::Market(op) => crate::market::check_operation(s, r, *op)?,
            EffectIr::Next { slot, value } => {
                require(ty(ReadIr::State(*slot))? == ty(*value)?, Fault::Type)?;

                // Distinct dynamic predicates may be mutually exclusive.
                // The batch rejects two actual writes before publication.
                if a.when.is_none() {
                    require(writes.insert(*slot), Fault::Conflict)?;
                }
            }
            EffectIr::Check(x) | EffectIr::Require(x) => require(ty(*x)? == Kind::Bool, Fault::Type)?,
            EffectIr::Record(x) => {
                ty(*x)?;
            }
            EffectIr::Transfer { from, to, amount, posting, notice, .. } => {
                let Kind::Account(unit) = ty(*from)? else {
                    return Err(Fault::Type);
                };

                require(
                    ty(*to)? == Kind::Account(unit) && ty(*amount)? == Kind::Money(unit),
                    Fault::Type,
                )?;

                if let ReadIr::Literal(millrace_symbols::dynamics::Value::Account(i)) = from {
                    let account = get(&s.accounts, *i)?;

                    require(
                        account.owner == r.recipient || account.delegates.contains(&r.recipient),
                        Fault::Access,
                    )?;
                }

                if let Posting::Advance(i) | Posting::Settle(i) = posting {
                    let c = get(&s.claims, *i)?;

                    require(c.loan == matches!(posting, Posting::Advance(_)), Fault::Type)?;
                }

                if let Some((i, _)) = notice {
                    let target = get(&s.routes, *i)?;

                    require(target.source == r.recipient, Fault::Access)?;
                    require(!target.ordered, Fault::Ordering)?;
                    require(target.fields == [Kind::Bool, Kind::Money(unit)], Fault::Type)?;
                }
            }
            EffectIr::Send { route, fields, .. } => {
                let target = get(&s.routes, *route)?;

                require(target.source == r.recipient, Fault::Access)?;
                require(!target.ordered, Fault::Ordering)?;
                require(target.fields.len() == fields.len(), Fault::Type)?;

                for (&field, &kind) in fields.iter().zip(&target.fields) {
                    require(ty(field)? == kind, Fault::Type)?;
                }
            }
            EffectIr::Rate { process, value }
            | EffectIr::Intensity { process, value }
            | EffectIr::Observe { process, value, .. }
            | EffectIr::Jump { process, value } => {
                ty(ReadIr::Process(*process))?;
                require(ty(*value)? == Kind::Real, Fault::Type)?;

                let hazard = matches!(
                    get(&s.processes, *process)?.dynamics,
                    millrace_symbols::dynamics::Dynamics::Hazard { .. }
                );

                require(hazard == matches!(a.effect, EffectIr::Intensity { .. }), Fault::Incompatible)?;

                require(
                    !matches!(a.effect, EffectIr::Rate { .. })
                        || get(&s.processes, *process)?.method == millrace_symbols::dynamics::Method::Linear,
                    Fault::Incompatible,
                )?;
            }
            EffectIr::Cancel(_) => require(a.when.is_none(), Fault::Cancellation)?,
        }
    }

    Ok(())
}

fn resolve_date(
    date: &millrace_model_ir::dynamics::Date,
    resolution: Resolution,
    minute: u16,
    hz: u32,
) -> Result<Option<u64>, Fault> {
    require(
        minute < 1440
            && hz != 0
            && date.offsets.len() <= 2
            && date.offsets.iter().all(|o| o.unsigned_abs() < 86400)
            && !(date.offsets.len() == 2 && date.offsets[0] == date.offsets[1]),
        Fault::Calendar,
    )?;

    let offset = match date.offsets.as_slice() {
        [only] => *only,
        _ if matches!(resolution, Resolution::Skip) => return Ok(None),
        list => *match resolution {
            Resolution::Earlier => list.iter().max(),
            Resolution::Later => list.iter().min(),
            _ => None,
        }
        .ok_or(Fault::Calendar)?,
    };

    let second = date
        .midnight
        .checked_add_signed(i64::from(minute) * 60 - i64::from(offset))
        .ok_or(Fault::Calendar)?;

    let tick = second.checked_mul(hz.into()).ok_or(Fault::InvalidTime)?;

    Ok(Some(tick))
}

pub fn civil_ticks(
    input: &[millrace_model_ir::dynamics::Date],
    resolution: Resolution,
    minute: u16,
    hz: u32,
    start: u64,
) -> Result<Vec<u64>, Fault> {
    let mut ticks = Vec::new();
    let mut dates = BTreeSet::new();

    for date in input {
        require(dates.insert(date.midnight), Fault::Calendar)?;

        let Some(tick) = resolve_date(date, resolution, minute, hz)? else {
            continue;
        };

        if tick >= start {
            ticks.push(tick)
        }
    }

    ticks.sort_unstable();
    require(ticks.windows(2).all(|p| p[0] != p[1]), Fault::Calendar)?;

    Ok(ticks)
}

fn calendar(s: &mut ScenarioIr) -> Result<(), Fault> {
    let mut id = DeliveryOrigin::CALENDAR_START;

    for c in &s.calendars {
        let route = get(&s.routes, c.route)?;

        require(c.minute < 1440 && route.fields.is_empty() && !route.ordered, Fault::Calendar)?;

        let mut dates = BTreeSet::new();

        for date in &c.dates {
            require(dates.insert(date.midnight), Fault::Calendar)?;

            let Some(tick) = resolve_date(date, c.resolution, c.minute, s.ticks_per_second)? else {
                continue;
            };

            if tick >= s.start {
                require(id < DeliveryOrigin::GENERATED_START, Fault::Exhausted)?;

                s.events.push(Delivery {
                    id,
                    occurrence: date.midnight,
                    revision: s.revision,
                    route: c.route,
                    occurred: tick,
                    at: Time::new(tick, c.batch),
                    precedence: None,
                    fields: Default::default(),
                });

                id = id.checked_add(1).ok_or(Fault::Exhausted)?;
            }
        }
    }

    Ok(())
}

pub mod families;

pub fn validate_scenario(s: ScenarioIr) -> Result<ValidatedScenario, Failure> {
    validate_members(s, &Default::default())
}

pub fn validate_members(
    mut s: ScenarioIr,
    ingress: &std::collections::BTreeMap<u64, u32>,
) -> Result<ValidatedScenario, Failure> {
    require(
        s.ticks_per_second != 0 && s.batch_limit != 0 && s.work_limit != 0 && s.start <= i64::MAX as u64,
        Fault::InvalidTime,
    )?;

    let owner = |i| get(&s.actors, i).map(|_| ());
    let actors = stable_names(s.actors.iter(), millrace_core::InstanceId)?;

    let mut states = BTreeSet::new();

    for state in &s.state {
        owner(state.owner)?;
        require(states.insert((state.owner, &state.name)), Fault::Duplicate)?;
        require(state.initial.kind(&s.accounts).is_some(), Fault::Type)?;
    }

    for a in &s.accounts {
        owner(a.owner)?;
        require(a.opening >= 0, Fault::Balance)?;

        for &delegate in &a.delegates {
            owner(delegate)?;
        }
    }

    require_distinct(s.processes.iter().map(|p| p.key))?;
    require_distinct(s.claims.iter().map(|c| c.key))?;
    require_distinct(s.market.tickets.iter().map(|t| t.key))?;

    for c in &s.claims {
        require(
            c.from != c.to && c.amount > 0 && get(&s.accounts, c.from)?.unit == get(&s.accounts, c.to)?.unit,
            Fault::Balance,
        )?;
    }

    crate::market::validate_market(&s)?;

    evolution::check(&s)?;

    let mut keys = BTreeSet::new();
    let mut driver_names = BTreeSet::new();
    let mut streams = BTreeMap::new();

    for d in &s.drivers {
        owner(d.owner)?;

        require(
            driver_names.insert((d.owner, &d.name)) && keys.insert((d.scope, d.key)),
            Fault::Duplicate,
        )?;

        millrace_stochastic::validate(d).map_err(|_| Fault::Incompatible)?;

        if let Coupling::Shared(key) = d.coupling
            && let Some(law) = streams.insert(key, d.law)
        {
            require(law == d.law, Fault::Incompatible)?;
        }
    }

    for p in &s.processes {
        owner(p.owner)?;

        let d = p.driver.map(|i| get(&s.drivers, i)).transpose()?;

        require(d.is_none_or(|d| d.owner == p.owner), Fault::Access)?;
        require(d.is_none_or(|d| d.law != Law::Unresolved), Fault::Unresolved)?;
        millrace_stochastic::validate_process(p, d).map_err(|_| Fault::Incompatible)?;

        for &(id, weight) in &p.links {
            require(get(&s.processes, id)?.owner == p.owner && weight.is_finite(), Fault::Access)?;
        }

        if let Some(g) = p.guard {
            let target = get(&s.routes, g.route)?;

            require(
                !target.ordered && target.source == p.owner && target.fields.is_empty(),
                Fault::Access,
            )?;
        }
    }

    let routes = stable_names(s.routes.iter().map(|r| &r.name), millrace_core::InboxId)?;
    let mut schemas = BTreeMap::new();
    let mut through = Vec::new();
    let mut observed = BTreeSet::new();

    for (i, r) in s.routes.iter().enumerate() {
        if let Some(fields) = schemas.insert(&r.event, &r.fields) {
            require(fields == &r.fields, Fault::Type)?;
        }

        check_route(&s, r).map_err(|fault| Failure { route: Some(i as u32), ..fault.into() })?;

        for action in &r.actions {
            if let EffectIr::Observe { process, through: end, value } = action.effect {
                require(action.when.is_none() && matches!(value, ReadIr::Field(_)), Fault::Incompatible)?;
                require((s.start..=i64::MAX as u64).contains(&end), Fault::InvalidTime)?;
                require(observed.insert(process), Fault::Conflict)?;
                through.resize(s.processes.len(), s.start);
                through[process as usize] = end;
            }
        }
    }

    require(s.events.iter().all(|e| e.id < DeliveryOrigin::CALENDAR_START), Fault::Duplicate)?;

    if let millrace_model_ir::dynamics::Retention::Required { archive, .. } = &s.retention {
        let mut seen = BTreeSet::new();

        for &i in archive {
            get(&s.routes, i)?;
            require(seen.insert(i), Fault::Duplicate)?;
        }
    }

    calendar(&mut s)?;
    s.events.sort_unstable_by_key(|e| (e.at, e.id));

    require_distinct(s.events.iter().map(|e| e.id))?;
    require_distinct(s.events.iter().map(|e| (e.route, e.occurrence, e.revision)))?;

    let mut writes = BTreeSet::new();

    for event in &s.events {
        let r = get(&s.routes, event.route)?;

        require(
            event.at.tick >= s.start && event.occurred <= event.at.tick && event.at.tick <= i64::MAX as u64,
            Fault::InvalidTime,
        )?;

        require(
            event.fields.len() == r.fields.len()
                && event.fields.iter().zip(&r.fields).all(|(v, &k)| v.kind(&s.accounts) == Some(k)),
            Fault::Type,
        )?;

        require(r.ordered == event.precedence.is_some(), Fault::Conflict)?;

        for v in event.fields.iter() {
            if let millrace_symbols::dynamics::Value::Account(i) = v {
                require(
                    s.market
                        .provider
                        .as_ref()
                        .is_some_and(|p| p.issues[i as usize].live(event.at.tick)),
                    Fault::Provider,
                )?;
            }
        }

        for action in &r.actions {
            match action.effect {
                EffectIr::Observe { process, through, .. } => {
                    require(event.at.tick <= through, Fault::Late)?;
                    observed.remove(&process);
                }
                EffectIr::Jump { process, .. } | EffectIr::Rate { process, .. } if !through.is_empty() => {
                    require(event.at.tick >= through[process as usize], Fault::Conflict)?;
                }
                _ => {}
            }

            if action.when.is_none()
                && let EffectIr::Next { slot, .. } = action.effect
            {
                require(
                    writes.insert((event.at, slot, ingress.get(&event.id).copied().unwrap_or(0))),
                    Fault::Conflict,
                )?;
            }
        }
    }

    if let Some(n) = &s.network {
        crate::network::validate_network(&s, n)?;
    }

    require(observed.is_empty(), Fault::Missing)?;

    Ok(ValidatedScenario(s, actors, routes, through))
}

use millrace_symbols::{Domain, Type};

pub fn boundary_kind(ty: &Type, units: &[String]) -> Result<Kind, Fault> {
    let unit = |u: &millrace_symbols::Basis| {
        if u.dimension.as_ref() != millrace_symbols::known::names::CURRENCY {
            return Err(Fault::Type);
        }

        units
            .iter()
            .position(|k| k.as_str() == u.identity.as_ref())
            .map(|i| i as u32)
            .ok_or(Fault::Missing)
    };

    Ok(match ty {
        Type::Bool => Kind::Bool,
        Type::Number(Domain::Int, m) if m.0.is_empty() => Kind::Int,
        Type::Number(Domain::Real, m) if m.0.is_empty() => Kind::Real,
        Type::Number(Domain::Rational, m) if m.0.is_empty() => Kind::Ratio,
        Type::Number(Domain::Int, m) if !m.0.is_empty() => {
            let asset = crate::market::instrument_basis(m, 1, units)?;

            if m.0.len() == 1 {
                Kind::Shares(asset)
            } else if m.0.len() == 2
                && m.0.iter().any(|(b, &p)| {
                    p.as_integer() == Some(-1)
                        && b.identity.as_ref() == format!("std.finance.Lot<{}>", units[asset as usize])
                })
            {
                Kind::LotSize(asset)
            } else {
                return Err(Fault::Type);
            }
        }
        Type::Number(Domain::Rational, m) if m.0.len() == 2 => {
            let asset = crate::market::instrument_basis(m, -1, units)?;
            let currency = m.0.iter().find(|(_, p)| p.as_integer() == Some(1)).ok_or(Fault::Type)?.0;

            Kind::Price { unit: unit(currency)?, asset }
        }
        Type::Number(Domain::Rational, m) if m.0.len() == 1 => {
            let (u, p) = m.0.first_key_value().unwrap();

            if p.as_integer() != Some(1) {
                return Err(Fault::Type);
            }

            Kind::Money(unit(u)?)
        }
        Type::Nominal(k, args) if k.as_ref() == millrace_symbols::known::names::ACCOUNT => {
            let [Type::Unit(u)] = args.as_ref() else {
                return Err(Fault::Type);
            };

            Kind::Account(unit(u)?)
        }
        _ => return Err(Fault::Type),
    })
}

pub fn compatible_transfer(from: &Type, to: &Type, amount: &Type) -> bool {
    if let Type::Nominal(k, args) = from
        && k.as_ref() == millrace_symbols::known::names::ACCOUNT
        && let [Type::Unit(u)] = args.as_ref()
    {
        to == from && amount == &Type::Number(Domain::Rational, millrace_symbols::Measure::basis(u.clone()))
    } else {
        false
    }
}

pub mod clocks;

/// Source and target measures must agree before the column is projected
/// to the narrower set of dynamic wire kinds.
pub fn publication_kind(ty: &Type, approximate: bool) -> Result<Kind, Fault> {
    match ty {
        Type::Bool if !approximate => Ok(Kind::Bool),
        Type::Number(domain, unit) if unit.0.is_empty() => match (domain, approximate) {
            (Domain::Int, false) => Ok(Kind::Int),
            (Domain::Rational, false) => Ok(Kind::Ratio),
            (Domain::Rational, true) => Ok(Kind::Real),
            _ => Err(Fault::Type),
        },
        _ => Err(Fault::Type),
    }
}
