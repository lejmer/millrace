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
