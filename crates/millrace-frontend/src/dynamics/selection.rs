//! Resolve an external run against a named, closed selection. Keep the
//! original numeric manifest path independent for existing jobs.
use super::{
    BTreeSet, Binding, E, Fault, Index, Issue, Job, Map, ReadIr, Role, SourceSpan, Value, bind_activation,
    boundary_kind,
};
use millrace_model_ir::{
    dynamics::{ActivationIr, RouteIr, ScenarioIr},
    economy::{Argument, EconomyIr, EndpointIr},
};
use millrace_symbols::{
    Symbol,
    dynamics::{Delivery, Time},
    market::{Grant, Provider},
};
use millrace_type_checker::economy::{account, argument};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    #[serde(default)]
    pub clocks: super::clocks::Settings,
    pub scenario: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub services: Option<super::services::Services>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub substitutions: Map<String, String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub parameters: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<super::services::Metrics>,
    #[serde(default)]
    pub rosters: Map<String, Vec<u64>>,
    pub provider: Option<Authority>,
    #[serde(default)]
    pub deliveries: Vec<Ingress>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Authority {
    pub name: String,
    pub version: u32,
    pub scope: u64,
    pub issues: Vec<Issuance>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issuance {
    pub resource: String,
    pub serial: u64,
    pub unit: String,
    pub opening: Option<i64>,
    pub max_opening: Option<i64>,
    pub from: u64,
    pub until: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ingress {
    pub id: u64,
    pub at: Time,
    pub endpoint: String,
    pub member: Option<u64>,
    pub event: String,
    pub fields: Map<String, Field>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum Field {
    Resource(String),
    Scalar(Value),
}

/// Compile once for each distinct selection, even across population roles.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Variant {
    pub mechanism: Symbol,
    pub models: Map<String, Symbol>,
}

#[derive(Default)]
pub(super) struct Projection {
    pub experiment: Option<super::periods::Experiment>,
    pub metrics: Option<super::services::Metrics>,
    pub names: super::services::Names,
    pub clocks: super::clocks::Settings,
    pub families: millrace_model_ir::economy::FamiliesIr,
    pub columns: Map<String, Vec<Value>>,
    pub sampled_arguments: BTreeSet<String>,
    pub account_paths: Vec<String>,
    pub routes: Map<String, u32>,
    pub sends: Map<String, Vec<(u32, u64)>>,
    // The destination kernel is shared by all incoming causal routes.
    pub aliases: Vec<(u32, u32)>,
    pub roles: Vec<(Variant, String)>,
    pub definitions: Map<Variant, ActivationIr>,
    pub model_names: Map<String, String>,
    pub endpoints: Map<String, std::sync::Arc<EndpointIr>>,
}

fn empty(s: &ScenarioIr) -> bool {
    let m = &s.market;

    s.network.is_none()
        && s.actors.is_empty()
        && s.state.is_empty()
        && s.accounts.is_empty()
        && s.claims.is_empty()
        && s.routes.is_empty()
        && s.events.is_empty()
        && s.calendars.is_empty()
        && s.drivers.is_empty()
        && s.processes.is_empty()
        && m.provider.is_none()
        && m.instruments.is_empty()
        && m.positions.is_empty()
        && m.quotes.is_empty()
        && m.venues.is_empty()
        && m.tickets.is_empty()
        && m.problems.is_empty()
        && m.institutions.mandates.is_empty()
        && m.institutions.desks.is_empty()
        && m.institutions.books.is_empty()
        && m.institutions.shops.is_empty()
}

fn issue_accounts(
    s: &mut ScenarioIr,
    economy: &EconomyIr,
    pin: Option<Authority>,
    result: &mut Projection,
    site: SourceSpan,
) -> Result<Map<String, u32>, Issue> {
    let error = |span| Issue::new(span, E::Dynamics(Fault::Provider, false));
    let mut slots = Map::new();
    let mut requests = Map::new();
    let mut serials = BTreeSet::new();

    if let Some(p) = pin {
        if p.name != "std.finance.Account" || p.version != 1 {
            return Err(error(site));
        }

        for grant in p.issues {
            if !serials.insert(grant.serial) || requests.insert(grant.resource.clone(), grant).is_some() {
                return Err(error(site));
            }
        }

        s.market.provider = Some(Provider {
            name: p.name,
            version: p.version,
            scope: p.scope,
            issues: Vec::with_capacity(requests.len()),
        });
    }

    for (name, o) in &economy.owners {
        let owner = u32::try_from(s.actors.len()).map_err(|_| Issue::new(o.site, E::ResourceLimit))?;

        s.actors.push(name.clone());

        for (resource, r) in &o.resources {
            let path = format!("{name}.{resource}");
            let request = requests.remove(&path).ok_or_else(|| error(o.site).with_related(r.site))?;
            let p = s.market.provider.as_mut().ok_or_else(|| error(o.site))?;

            let unit = economy
                .units
                .iter()
                .position(|k| *k == request.unit)
                .ok_or_else(|| error(r.site))? as u32;

            let grant = Grant {
                serial: request.serial,
                owner,
                unit,
                scope: p.scope,
                from: request.from,
                until: request.until,
            };

            let account = account(r, &economy.units, owner, grant, s.start, p.scope)
                .map_err(|f| Issue::new(o.site, E::Dynamics(f, false)).with_related(r.site))?;

            let slot = u32::try_from(s.accounts.len()).map_err(|_| Issue::new(r.site, E::ResourceLimit))?;

            let varying = result.columns.remove(&path);

            match (request.opening, request.max_opening) {
                (Some(n), None) if varying.is_none() && account.opening == n => {}
                (None, Some(limit)) if economy.counts.contains_key(name) && account.opening <= limit => {
                    if let Some(values) = varying {
                        let openings = values
                            .into_iter()
                            .map(|v| match v {
                                Value::Money { minor, .. } if minor <= limit => Ok(minor),
                                _ => Err(error(o.site).with_related(r.site)),
                            })
                            .collect::<Result<_, _>>()?;

                        result.families.openings.insert(slot, openings);
                    }
                }
                _ => return Err(error(o.site).with_related(r.site)),
            }

            slots.insert(path, slot);
            s.accounts.push(account);
            p.issues.push(grant);
        }
    }

    if !requests.is_empty() {
        return Err(error(site));
    }

    Ok(slots)
}

impl Projection {
    pub fn resolve(
        workspace: &super::Workspace,
        module: &str,
        index: &Index,
        job: &mut Job,
        economy: &EconomyIr,
        selection: Selection,
        site: SourceSpan,
    ) -> Result<Self, Issue> {
        let s = &mut job.scenario;

        if !empty(s) || !job.bindings.is_empty() || !job.units.is_empty() {
            return Err(Issue::new(site, E::Duplicate));
        }

        if let Some(error) = index.diagnostics.iter().next() {
            return Err(error.clone());
        }

        let mut result = Self { clocks: selection.clocks, ..Self::default() };
        let mut selected;

        let economy = if !economy.counts.is_empty() || !economy.deferred.is_empty() || !selection.rosters.is_empty() {
            if economy.counts.values().any(|&count| count == 0) {
                super::economy::topology(index, economy)?;
            }

            selected = economy.clone();

            super::economy::materialize(
                workspace,
                index,
                &mut selected,
                selection.rosters,
                s.realisation,
                &mut result,
                site,
            )?;

            &selected
        } else {
            economy
        };

        let slots = issue_accounts(s, economy, selection.provider, &mut result, site)?;

        job.units.clone_from(&economy.units);

        let mut substitutions = selection.substitutions;
        let mut parameters = selection.parameters;

        result.metrics = selection.metrics;

        if result.metrics.is_some() && (job.series.is_some() || job.experiment.is_some()) {
            return Err(Issue::new(site, E::Duplicate));
        }

        let mut sources = Map::new();
        let mut reads = vec![];

        for (i, (owner, o)) in economy.owners.iter().enumerate() {
            for (key, role) in &o.roles {
                let path = format!("{owner}.{key}");

                let replacement = substitutions
                    .remove(&path)
                    .map(|name| {
                        index
                            .resolve(&role.mechanism.module, &name)
                            .ok_or_else(|| Issue::source(role.site, E::Unknown, name))
                    })
                    .transpose()?;

                let id = replacement.as_ref().unwrap_or(&role.mechanism);

                let mut models = Map::new();

                if !substitutions.is_empty() {
                    let prefix = format!("{path}.");

                    let scope = if module.is_empty() {
                        &id.module
                    } else {
                        module
                    };

                    while let Some((target, _)) = substitutions.range(prefix.clone()..).next() {
                        let Some(local) = target.strip_prefix(&prefix) else {
                            break;
                        };

                        let local = local.to_owned();
                        let name = substitutions.remove(&target.clone()).unwrap();

                        let selected = index
                            .resolve(scope, &name)
                            .ok_or_else(|| Issue::source(role.site, E::Unknown, name))?;

                        models.insert(local, selected);
                    }
                }

                let variant = Variant { mechanism: id.clone(), models };

                if let std::collections::btree_map::Entry::Vacant(slot) = result.definitions.entry(variant.clone()) {
                    let node = index
                        .node(id)
                        .filter(|n| n.kind() == millrace_syntax::Kind::Mechanism)
                        .ok_or_else(|| Issue::new(role.site, E::Unknown))?;

                    let activation =
                        millrace_binder::routine::bind_variant(index, id.clone(), node, variant.models.clone())?;

                    // Keep the storage indices of authored fixed values. A
                    // currency can also appear only in a payload or default.
                    let mut extra = Vec::new();

                    for port in &activation.boundaries {
                        for ty in &port.fields {
                            super::economy::collect_units(ty, &mut extra);
                        }
                    }

                    extra.sort();
                    extra.dedup();

                    for unit in extra {
                        if !job.units.contains(&unit) {
                            job.units.push(unit);
                        }
                    }

                    slot.insert(activation);
                }

                let a = &result.definitions[&variant];

                for (member, use_site) in &a.computation.instances {
                    result
                        .model_names
                        .insert(format!("{path}.{member}"), use_site.definition.qualified());
                }

                if replacement.is_some() {
                    let node = index.node(&role.mechanism).ok_or_else(|| Issue::new(role.site, E::Unknown))?;
                    let original = bind_activation(index, role.mechanism.clone(), node)?;

                    millrace_type_checker::economy::substitute(&original, a).map_err(|f| {
                        Issue::new(role.site, E::Dynamics(f, false)).with_related(node.significant_span())
                    })?;
                }

                let mut binding = Binding {
                    actor: i as u32,
                    declaration: id.qualified(),
                    ..Binding::default()
                };

                let mut inputs = 0;

                for port in &a.boundaries {
                    let parameter = matches!(port.role, Role::Parameter);

                    if !parameter && !matches!(port.role, Role::Input) {
                        continue;
                    }

                    let Some((arg, origin)) = role.arguments.get(&port.name) else {
                        if parameter && a.defaults.contains_key(&port.name) {
                            continue;
                        }

                        return Err(Issue::new(role.site, E::Missing).with_related(port.site));
                    };

                    inputs += 1;

                    let resource = match arg {
                        Argument::Fixed(_) => None,
                        Argument::Inventory(n) | Argument::Principal(n) => {
                            if parameter {
                                return Err(Issue::new(*origin, E::TypeMismatch));
                            }

                            let slot = slots
                                .get(&format!("{owner}.{n}"))
                                .ok_or_else(|| Issue::new(*origin, E::Inaccessible))?;

                            reads.push((
                                job.bindings.len(),
                                port.name.clone(),
                                *slot,
                                arg,
                                boundary_kind(&port.ty, &job.units)
                                    .map_err(|_| Issue::new(*origin, E::TypeMismatch))?,
                                *origin,
                            ));

                            continue;
                        }
                        Argument::Handle(n) | Argument::Posted(n) | Argument::Available(n) => {
                            let slot = *slots
                                .get(&format!("{owner}.{n}"))
                                .ok_or_else(|| Issue::new(*origin, E::Inaccessible))?;

                            Some((slot, &s.accounts[slot as usize]))
                        }
                    };

                    let read = argument(arg, &port.ty, &job.units, parameter, resource, binding.actor)
                        .map_err(|f| Issue::new(*origin, E::Dynamics(f, false)).with_related(port.site))?;

                    if parameter {
                        let ReadIr::Literal(value) = read else {
                            return Err(Issue::new(*origin, E::TypeMismatch));
                        };

                        binding.parameters.insert(port.name.clone(), value);
                    } else {
                        binding.inputs.insert(port.name.clone(), read);
                    }
                }

                for port in &a.boundaries {
                    if matches!(port.role, Role::Parameter) {
                        let name = format!("{path}.{}", port.name);

                        if let Some(value) = parameters.remove(&name) {
                            if result.sampled_arguments.contains(&name) {
                                let origin = role.arguments.get(&port.name).map_or(role.site, |(_, site)| *site);

                                return Err(Issue::source(origin, E::SampledParameter, name).with_related(port.site));
                            }

                            if matches!(value, Value::Account(_))
                                || value.kind(&[]) != boundary_kind(&port.ty, &job.units).ok()
                            {
                                return Err(Issue::new(port.site, E::TypeMismatch));
                            }

                            binding.parameters.insert(port.name.clone(), value);
                        }
                    }
                }

                if inputs != role.arguments.len() {
                    return Err(Issue::new(role.site, E::Unknown));
                }

                for (port, e) in &a.endpoints {
                    let name = format!("{owner}.{key}.{port}");

                    result.endpoints.insert(name.clone(), e.clone());

                    if e.outgoing {
                        sources.insert(name, i as u32);
                        continue;
                    }

                    let route = u32::try_from(s.routes.len()).map_err(|_| Issue::new(role.site, E::ResourceLimit))?;

                    let fields = e
                        .fields
                        .iter()
                        .map(|(_, ty)| boundary_kind(ty, &job.units))
                        .collect::<Result<_, _>>()
                        .map_err(|f| Issue::new(e.site, E::Dynamics(f, false)))?;

                    result.routes.insert(name.clone(), route);

                    if e.observation {
                        binding.observations.insert(port.clone(), route);
                    } else {
                        binding.route = Some(route);
                    }

                    s.routes.push(RouteIr {
                        name,
                        source: i as u32,
                        recipient: i as u32,
                        event: e.event.qualified(),
                        fields,
                        validity: None,
                        ordered: false,
                        call: None,
                        actions: vec![],
                    });
                }

                result.roles.push((variant, key.clone()));
                job.bindings.push(binding);
            }
        }

        if !parameters.is_empty() || !substitutions.is_empty() {
            return Err(Issue::new(site, E::Unknown));
        }

        let absent = |path: &str| {
            path.split_once('.')
                .is_some_and(|(owner, _)| economy.counts.get(owner) == Some(&0))
        };

        if !economy.counts.values().any(|&count| count == 0) {
            millrace_type_checker::economy::topology(economy, &result.endpoints)?;
        }

        let mut commands = Map::new();

        for (name, link) in &economy.links {
            if absent(&link.source) {
                continue;
            }

            if absent(&link.destination) {
                result.sends.entry(link.source.clone()).or_default();
                continue;
            }

            let target = *result
                .routes
                .get(&link.destination)
                .ok_or_else(|| Issue::new(link.site, E::Unknown))?;

            let mut route = s.routes[target as usize].clone();

            route.source = *sources.get(&link.source).ok_or_else(|| Issue::new(link.site, E::Unknown))?;
            route.name = name.clone();

            let observation = result.endpoints[&link.destination].observation;

            let id = if observation {
                target
            } else {
                u32::try_from(s.routes.len()).map_err(|_| Issue::new(link.site, E::ResourceLimit))?
            };

            if result.endpoints[&link.source].command {
                commands.insert(name.clone(), (id, link.site));
            }

            let delay = link
                .delay
                .ticks(s.ticks_per_second)
                .filter(|t| *t <= i64::MAX as u64)
                .ok_or_else(|| Issue::new(link.site, E::Dynamics(Fault::InvalidTime, false)))?;

            result.sends.entry(link.source.clone()).or_default().push((id, delay));

            if observation {
                s.routes[id as usize] = route;
            } else {
                result.aliases.push((target, id));
                s.routes.push(route);
            }
        }

        for (endpoint, start) in &economy.starts {
            use sha2::{Digest, Sha256};

            if absent(endpoint) {
                continue;
            }

            if !result.routes.contains_key(endpoint) {
                return Err(Issue::new(start.site, E::Unknown));
            }

            let digest = Sha256::digest(endpoint.as_bytes());
            let id = u64::from_le_bytes(digest[..8].try_into().unwrap()) & ((1 << 62) - 1);

            let fields = result.endpoints[endpoint]
                .fields
                .iter()
                .map(
                    |(key, _)| match start.fields.get(key).ok_or_else(|| Issue::new(start.site, E::Missing))? {
                        Argument::Fixed(v) => Ok(*v),
                        Argument::Handle(n) => slots
                            .get(n)
                            .copied()
                            .map(Value::Account)
                            .ok_or_else(|| Issue::new(start.site, E::Unknown)),
                        _ => Err(Issue::new(start.site, E::TypeMismatch)),
                    },
                )
                .collect::<Result<_, _>>()?;

            s.events.push(Delivery {
                id,
                occurrence: id,
                revision: s.revision,
                route: result.routes[endpoint],
                occurred: s.start,
                at: Time::new(s.start, 0),
                precedence: None,
                fields,
            });
        }

        for input in selection.deliveries {
            if input.at == Time::new(s.start, 0) && economy.starts.contains_key(&input.endpoint) {
                return Err(Issue::new(site, E::Duplicate));
            }

            let route = *result
                .routes
                .get(&input.endpoint)
                .ok_or_else(|| Issue::source(site, E::Unknown, input.endpoint.as_str()))?;

            let e = &result.endpoints[&input.endpoint];
            let error = || Issue::new(site, E::TypeMismatch).with_related(e.site);

            let recipient = s.routes[route as usize].recipient;

            match (result.families.domains.get(&recipient), input.member) {
                (Some(domain), Some(key)) => {
                    let lane = domain.lane(key).ok_or_else(error)?;

                    result.families.ingress.insert(input.id, lane);
                }
                (None, None) => {}
                _ => return Err(error()),
            }

            if e.event.qualified() != input.event || e.fields.len() != input.fields.len() {
                return Err(error());
            }

            let fields = e
                .fields
                .iter()
                .map(|(field, _)| match input.fields.get(field) {
                    Some(Field::Scalar(Value::Account(_))) | None => Err(error()),
                    Some(Field::Scalar(v)) => Ok(*v),
                    Some(Field::Resource(n)) => {
                        let slot = *slots.get(n).ok_or_else(error)?;
                        let owner = s.accounts[slot as usize].owner;

                        if owner != recipient && result.families.domains.contains_key(&owner) {
                            return Err(error());
                        }

                        Ok(Value::Account(slot))
                    }
                })
                .collect::<Result<_, _>>()?;

            s.events.push(Delivery {
                id: input.id,
                occurrence: input.id,
                revision: s.revision,
                route,
                occurred: input.at.tick,
                at: input.at,
                precedence: None,
                fields,
            });
        }

        if let Some(services) = selection.services {
            result.names = services.install(s, &job.units, &slots, &result.routes, &commands, site)?;
        }

        for (i, port, account, operation, kind, origin) in reads {
            let read = millrace_type_checker::economy::service_read(s, account, operation, kind, job.bindings[i].actor)
                .map_err(|f| Issue::new(origin, E::Dynamics(f, false)))?;

            job.bindings[i].inputs.insert(port, read);
        }

        result.account_paths.resize_with(slots.len(), String::new);

        for (path, slot) in slots {
            result.account_paths[slot as usize] = path;
        }

        Ok(result)
    }
}
