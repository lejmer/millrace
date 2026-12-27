//! Specialise identity and storage only. Actions and kernels remain shared.
use millrace_core::{InboxId, InstanceId};
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::{
    dynamics::DynamicPlan,
    families::{Axis, FamilyPlan},
};
use millrace_model_ir::economy::FamiliesIr;
use millrace_symbols::dynamics::Value;
use sha2::{Digest, Sha256};

fn keyed(tag: u8, parent: u64, key: u64) -> u64 {
    let digest = Sha256::new()
        .chain_update(b"millrace.member.v1")
        .chain_update([tag])
        .chain_update(parent.to_le_bytes())
        .chain_update(key.to_le_bytes())
        .finalize();

    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

fn distinct(ids: impl Iterator<Item = u64>) -> Result<(), Fault> {
    let mut keys: Vec<_> = ids.collect();

    keys.sort_unstable();

    if keys.windows(2).any(|p| p[0] == p[1]) {
        return Err(Fault::Duplicate);
    }

    Ok(())
}

pub fn expand(plan: DynamicPlan, ir: FamiliesIr) -> Result<DynamicPlan, Fault> {
    let mut p = plan.into_tables();
    let width = |id: u32| ir.domains.get(&id).map_or(1, |d| d.count);

    let owner = |i: usize| {
        let r = &p.routes[i];

        if ir.domains.contains_key(&r.recipient) {
            r.recipient
        } else {
            r.source
        }
    };

    let actors = Axis::new((0..p.actors.len() as u32).map(width)).ok_or(Fault::Exhausted)?;
    let states = Axis::new(p.state.iter().map(|s| width(s.owner))).ok_or(Fault::Exhausted)?;
    let accounts = Axis::new(p.accounts.iter().map(|a| width(a.owner))).ok_or(Fault::Exhausted)?;
    let routes = Axis::new((0..p.routes.len()).map(|i| width(owner(i)))).ok_or(Fault::Exhausted)?;

    let histories = Axis::new(p.history_needs.iter().enumerate().map(|(i, need)| {
        if need.latest || need.archive || need.window.is_some() {
            width(owner(i))
        } else {
            0
        }
    }))
    .ok_or(Fault::Exhausted)?;

    let id = |tag, base, actor, lane| ir.domains.get(&actor).map_or(base, |d| keyed(tag, base, d.key(lane)));

    let mut instances = Vec::with_capacity(actors.size());

    for (i, key) in p.actor_ids.iter().enumerate() {
        let actor = i as u32;

        instances.extend((0..width(actor)).map(|l| InstanceId(id(0, key.0, actor, l))));
    }

    distinct(instances.iter().map(|k| k.0))?;

    let actor_templates = std::mem::replace(&mut p.actor_ids, instances.into());

    let mut inboxes = Vec::with_capacity(routes.size());

    for (i, key) in p.route_ids.iter().enumerate() {
        let actor = owner(i);

        inboxes.extend((0..width(actor)).map(|l| InboxId(id(1, key.0, actor, l))));
    }

    distinct(inboxes.iter().map(|k| k.0))?;

    let route_templates = std::mem::replace(&mut p.route_ids, inboxes.into());

    let mut issued = Vec::with_capacity(accounts.size());
    let mut grants = Vec::with_capacity(accounts.size());

    for (i, a) in p.accounts.iter().enumerate() {
        for lane in 0..width(a.owner) {
            let mut account = a.clone();
            let mut grant = p.market.grants[i];

            account.owner = actors.slot(a.owner, lane);

            if let Some(col) = ir.openings.get(&(i as u32)) {
                account.opening = col[lane as usize]
            }

            grant.owner = account.owner;
            grant.serial = id(2, grant.serial, a.owner, lane);
            issued.push(account);
            grants.push(grant);
        }
    }

    distinct(grants.iter().map(|g| g.serial))?;

    let (positions, mandates) = expand_market(&mut p.market, &p.accounts, &actors, &accounts, &routes, &ir.domains)?;

    p.accounts = issued.into();
    p.market.grants = grants.into();

    let mut events = Vec::new();

    for event in p.events.iter() {
        let actor = owner(event.route as usize);
        let target = ir.ingress.get(&event.id);
        let lanes = target.map_or_else(|| 0..width(actor), |&l| l..l + 1);

        events.try_reserve(lanes.len()).map_err(|_| Fault::Exhausted)?;

        for lane in lanes {
            let mut e = event.clone();

            if target.is_none() && ir.domains.contains_key(&actor) {
                e.id = id(3, e.id, actor, lane) & ((1 << 62) - 1);
                e.occurrence = e.id;
            }

            e.route = routes.slot(e.route, lane);

            if accounts.size() != 0 {
                e.fields = event
                    .fields
                    .iter()
                    .map(|v| match v {
                        Value::Account(i) => Value::Account(accounts.slot(i, lane)),
                        x => x,
                    })
                    .collect();
            }

            events.push(e);
        }
    }

    distinct(events.iter().map(|e| e.id))?;
    events.sort_unstable_by_key(|e| (e.at, e.id));
    p.events = events.into();

    p.families = Some(Box::new(FamilyPlan {
        positions,
        mandates,
        actor_templates,
        route_templates,
        actors,
        routes,
        histories,
        states,
        accounts,
        domains: ir.domains,
        initial: ir.states,
        parameters: ir.parameters,
        columns: ir.columns,
        sampled: ir.sampled,
    }));

    Ok(DynamicPlan::from_lowered(p))
}

/// The checker limits population trading to managed books. Policies,
/// command routes and validation sites remain one per template.
fn expand_market(
    m: &mut millrace_execution_ir::market::MarketPlan,
    templates: &[millrace_symbols::dynamics::Account],
    actors: &Axis,
    accounts: &Axis,
    routes: &Axis,
    domains: &std::collections::BTreeMap<u32, millrace_symbols::dynamics::MemberDomain>,
) -> Result<(Axis, Axis), Fault> {
    use millrace_symbols::market::Side;

    let width = |account| accounts.range(account).len() as u32;
    let positions = Axis::new(m.positions.iter().map(|p| width(p.account))).ok_or(Fault::Exhausted)?;
    let mandates = Axis::new(m.institutions.mandates.iter().map(|p| width(p.account))).ok_or(Fault::Exhausted)?;

    let tickets =
        Axis::new(m.tickets.iter().map(|t| width(m.positions[t.position as usize].account))).ok_or(Fault::Exhausted)?;

    let mut supply = vec![0i64; m.instruments.len()];

    for i in &mut m.instruments {
        i.issuer = actors.slot(i.issuer, 0);
    }

    for v in &mut m.venues {
        v.operator = actors.slot(v.operator, 0);
        v.fee_account = accounts.slot(v.fee_account, 0);
        v.clearing_route = routes.slot(v.clearing_route, 0);
    }

    for b in &mut m.institutions.books {
        for (r, _) in &mut b.tape {
            *r = routes.slot(*r, 0);
        }
    }

    // The service arrays keep their indices. Their parties and inventory
    // can shift when a preceding population expands into physical slots.
    for desk in &mut m.institutions.desks {
        desk.lender = accounts.slot(desk.lender, 0);
        desk.borrower = mandates.slot(desk.borrower, 0);
    }

    for shop in &mut m.institutions.shops {
        shop.worker = accounts.slot(shop.worker, 0);
        shop.producer = mandates.slot(shop.producer, 0);
        shop.position = positions.slot(shop.position, 0);
    }

    let mut holdings = Vec::with_capacity(positions.size());

    for p in &m.positions {
        let issued = p.opening.checked_mul(width(p.account).into()).ok_or(Fault::Balance)?;
        let total = &mut supply[p.instrument as usize];

        *total = total.checked_add(issued).ok_or(Fault::Balance)?;

        for account in accounts.range(p.account) {
            holdings.push(millrace_symbols::market::Position { account, ..*p });
        }
    }

    let mut orders = Vec::with_capacity(tickets.size());

    m.offsets.fill(0);

    for t in &m.tickets {
        let account = m.positions[t.position as usize].account;
        let owner = templates[account as usize].owner;
        let side = 2 * t.venue as usize + usize::from(t.side == Side::Sell);

        for lane in 0..width(account) {
            let key = domains.get(&owner).map_or(t.key, |d| keyed(4, t.key, d.key(lane)));
            let position = positions.slot(t.position, lane);

            orders.push(millrace_symbols::market::Ticket { position, key, ..*t });
            m.offsets[side + 1] += 1;
        }
    }

    distinct(orders.iter().map(|t| t.key))?;

    for i in 1..m.offsets.len() {
        m.offsets[i] += m.offsets[i - 1];
    }

    let mut members = Vec::with_capacity(mandates.size());

    for member in &m.institutions.mandates {
        for lane in 0..width(member.account) {
            let account = accounts.slot(member.account, lane);
            let tickets = member.tickets.map(|pair| pair.map(|i| tickets.slot(i, lane)));

            members.push(millrace_symbols::institutions::Mandate { account, tickets, ..*member });
        }
    }

    m.institutions.mandates = members;
    m.positions = holdings.into();
    m.tickets = orders.into();

    Ok((positions, mandates))
}
