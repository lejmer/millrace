//! Immutable definition and selection queries. The VM only evaluates
//! fixed values here. Issuance and delivery require a separate run binding.
use super::{
    Data, E, Index, Issue, Limits, Machine, Map, ProcedurePlan, SourceSpan, Value, Workspace, boundary_kind, external,
    procedure,
};
use millrace_base::{Cancellation, Cancelled};
use millrace_binder::routine::{bind_actor, bind_population};
use millrace_model_ir::economy::{ActorIr, Argument, CreationIr, EconomyIr, InstanceIr, ResourceIr, RoleIr};
use millrace_symbols::{Symbol, Type};
use std::sync::Arc;

mod samples;

pub(super) use samples::materialize;

pub struct Actor {
    pub ir: ActorIr,
    plan: ProcedurePlan,
}

pub type ActorResult = Result<Actor, Issue>;
pub type EconomyResult = Result<EconomyIr, Issue>;

pub(super) fn collect_units(ty: &Type, units: &mut Vec<String>) {
    match ty {
        Type::Unit(u) => units.push(u.identity.to_string()),
        Type::Number(_, m) => units.extend(m.0.keys().map(|u| u.identity.to_string())),
        Type::Nominal(_, args) => {
            for t in args.iter() {
                collect_units(t, units)
            }
        }
        _ => {}
    }
}

/// Cache machine scratch for the duration of a selection. Every invocation
/// fills all ports, and the VM resets memoized demands between owners.
struct Initializer<'a> {
    ir: &'a CreationIr,
    vm: Machine<'a>,
    ports: Vec<Option<Data>>,
    entries: Vec<usize>,
    results: Vec<Data>,
}

impl<'a> Initializer<'a> {
    fn prepare(ir: &'a CreationIr, plan: &'a ProcedurePlan, site: SourceSpan) -> Result<Self, Issue> {
        let vm = Machine::prepare(plan, Limits::default()).ok_or_else(|| Issue::new(site, E::ResourceLimit))?;
        let mut entries = Vec::with_capacity(ir.demands.len() + 2);

        entries.push(ir.computation.before);
        entries.extend(&ir.demands);
        entries.push(ir.computation.after);

        let results = Vec::with_capacity(entries.len());

        Ok(Self {
            ir,
            vm,
            entries,
            ports: vec![None; ir.computation.routines.ports.len()],
            results,
        })
    }

    fn bind(
        &mut self,
        supplied: impl Fn(&str) -> Option<Data>,
        samples: &[millrace_model_ir::economy::SampleIr],
        site: SourceSpan,
    ) -> Result<(), Issue> {
        let failure = |e| procedure::failure(e, site);

        self.ports.fill(None);

        for (name, (i, _)) in &self.ir.ports {
            if samples.iter().any(|s| &s.name == name) {
                continue;
            }

            self.ports[*i] = Some(if let Some(v) = supplied(name) {
                v
            } else if let Some(entry) = self.ir.defaults.get(name) {
                self.vm
                    .activate_into(&[*entry], &self.ports, &mut self.results)
                    .map_err(failure)?;

                self.results.pop().unwrap()
            } else {
                return Err(Issue::source(site, E::Missing, name.as_str()));
            });
        }

        Ok(())
    }

    fn evaluate(&mut self, supplied: &Map<String, usize>, values: &[Data], site: SourceSpan) -> Result<&[Data], Issue> {
        self.bind(|name| supplied.get(name).map(|&i| values[i].clone()), &[], site)?;

        let failure = |e| procedure::failure(e, site);

        self.vm
            .activate_into(&self.entries, &self.ports, &mut self.results)
            .map_err(failure)?;

        Ok(&self.results[1..self.results.len() - 1])
    }
}

fn instantiate(
    actor: &ActorIr,
    definition: Symbol,
    results: &[Data],
    units: &[String],
    site: SourceSpan,
) -> Result<InstanceIr, Issue> {
    let mut resources = Map::new();
    let mut roles = Map::new();
    let ir = &actor.creation;

    let value = |i: usize, origin| -> Result<Value, Issue> {
        let ty = &ir.computation.routines.entries[ir.demands[i]].result;

        boundary_kind(ty, units)
            .and_then(|kind| external(&results[i], kind))
            .map_err(|_| Issue::new(site, E::TypeMismatch).with_related(origin))
    };

    for (key, r) in &actor.resources {
        let opening = value(r.opening, r.site)?;

        if !matches!(opening, Value::Money { minor: 0.., .. }) {
            return Err(Issue::new(site, E::Domain).with_related(r.site));
        }

        resources.insert(key.clone(), ResourceIr { account: r.account.clone(), opening, site: r.site });
    }

    for (key, r) in &actor.roles {
        let mut arguments = Map::new();

        for (k, (arg, origin)) in &r.arguments {
            let input = match arg {
                Argument::Fixed(i) => Argument::Fixed(value(*i, *origin)?),
                Argument::Handle(n) => Argument::Handle(n.clone()),
                Argument::Posted(n) => Argument::Posted(n.clone()),
                Argument::Available(n) => Argument::Available(n.clone()),
                Argument::Inventory(n) => Argument::Inventory(n.clone()),
                Argument::Principal(n) => Argument::Principal(n.clone()),
            };

            arguments.insert(k.clone(), (input, *origin));
        }

        roles.insert(
            key.clone(),
            RoleIr {
                mechanism: r.mechanism.clone(),
                arguments,
                site: r.site,
            },
        );
    }

    Ok(InstanceIr { definition, resources, roles, site })
}

impl Workspace {
    pub(crate) fn actor(&self, index: &Index, id: Symbol, c: &dyn Cancellation) -> Result<Arc<ActorResult>, Cancelled> {
        let cache = self.actors.lock().unwrap().entry(id.clone()).or_default().clone();

        cache.get(c, |stop| {
            stop.check()?;

            let node = index.node(&id).expect("resolved actor");

            Ok(bind_actor(index, id, node).and_then(|ir| {
                let plan = procedure::compile(&ir.creation.computation.routines, ir.site)?;

                Ok(Actor { ir, plan })
            }))
        })
    }

    pub fn economy(
        &self,
        module: &str,
        name: &str,
        c: &dyn Cancellation,
    ) -> Result<Option<Arc<EconomyResult>>, Cancelled> {
        let index = self.index(c)?;

        let Some(id) = index.resolve(module, name) else {
            return Ok(None);
        };

        let cache = self.economies.lock().unwrap().entry(id.clone()).or_default().clone();

        cache
            .get(c, |stop| {
                let node = index.node(&id).expect("resolved scenario");
                let site = node.significant_span();

                let population = match bind_population(&index, id, node) {
                    Ok(p) => p,
                    Err(e) => return Ok(Err(e)),
                };

                let mut types = Map::new();
                let mut units = Vec::new();

                for owner in population.owners.values() {
                    stop.check()?;

                    if let std::collections::btree_map::Entry::Vacant(slot) = types.entry(owner.definition.clone()) {
                        let actor = self.actor(&index, owner.definition.clone(), stop)?;

                        let ir = match actor.as_ref() {
                            Ok(a) => &a.ir,
                            Err(e) => return Ok(Err(e.clone().at_use(owner.site))),
                        };

                        for r in ir.resources.values() {
                            collect_units(&r.account, &mut units);
                        }

                        for entry in &ir.creation.demands {
                            collect_units(&ir.creation.computation.routines.entries[*entry].result, &mut units);
                        }

                        slot.insert(actor);
                    }
                }

                for entry in &population.creation.demands {
                    collect_units(&population.creation.computation.routines.entries[*entry].result, &mut units);
                }

                units.sort();
                units.dedup();

                let config = &population.creation;

                let run = || {
                    let plan = procedure::compile(&config.computation.routines, site)?;
                    let mut setup = Initializer::prepare(config, &plan, site)?;
                    let args = setup.evaluate(&Map::new(), &[], site)?;
                    let mut machines = Map::new();

                    for (id, a) in &types {
                        let actor = a.as_ref().as_ref().unwrap();

                        machines.insert(id, (&actor.ir, Initializer::prepare(&actor.ir.creation, &actor.plan, site)?));
                    }

                    let mut owners = Map::new();
                    let mut counts = Map::new();
                    let mut deferred = Map::new();

                    for (key, o) in population.owners {
                        let (ir, vm) = machines.get_mut(&o.definition).unwrap();

                        if let Some(i) = o.count {
                            let Data::Num(millrace_numerics::Number::Int(n)) = args[i] else {
                                return Err(Issue::new(o.site, E::TypeMismatch));
                            };

                            let count = u32::try_from(n).map_err(|_| Issue::new(o.site, E::Domain))?;

                            if u64::from(count) > millrace_model_ir::economy::MAX_MEMBERS {
                                return Err(Issue::new(o.site, E::ResourceLimit));
                            }

                            counts.insert(key.clone(), count);
                        }

                        if !ir.samples.is_empty() {
                            vm.bind(|name| o.arguments.get(name).map(|&i| args[i].clone()), &ir.samples, o.site)?;

                            for sample in &ir.samples {
                                millrace_type_checker::routine::sampling::check_arguments(
                                    &ir.creation.computation.routines,
                                    sample.entry,
                                    &vm.ports,
                                )?;

                                if let Err(error) = vm.vm.activate_into(&[sample.entry], &vm.ports, &mut vm.results)
                                    && !matches!(error.cause, millrace_vm::procedure::Cause::MissingPort(_))
                                {
                                    return Err(procedure::failure(error, sample.site));
                                }
                            }

                            deferred.insert(
                                key,
                                millrace_model_ir::economy::DeferredIr {
                                    definition: o.definition,
                                    arguments: o.arguments.iter().map(|(k, &i)| (k.clone(), args[i].clone())).collect(),
                                    resources: ir
                                        .resources
                                        .iter()
                                        .map(|(k, r)| (k.clone(), r.account.clone()))
                                        .collect(),
                                    roles: ir.roles.iter().map(|(k, r)| (k.clone(), r.mechanism.clone())).collect(),
                                    site: o.site,
                                },
                            );

                            continue;
                        }

                        let results = vm.evaluate(&o.arguments, args, o.site)?;

                        owners.insert(key, instantiate(ir, o.definition, results, &units, o.site)?);
                    }

                    let mut starts = Map::new();

                    for (target, start) in population.starts {
                        let mut fields = Map::new();

                        for (key, arg) in start.fields {
                            let value = match arg {
                                Argument::Fixed(i) => {
                                    let ty = &config.computation.routines.entries[config.demands[i]].result;

                                    Argument::Fixed(
                                        boundary_kind(ty, &units)
                                            .and_then(|k| external(&args[i], k))
                                            .map_err(|f| Issue::new(start.site, E::Dynamics(f, false)))?,
                                    )
                                }
                                Argument::Handle(n) => Argument::Handle(n),
                                _ => return Err(Issue::new(start.site, E::InvalidCall)),
                            };

                            fields.insert(key, value);
                        }

                        starts.insert(
                            target,
                            millrace_model_ir::economy::StartIr { event: start.event, fields, site: start.site },
                        );
                    }

                    let economy = EconomyIr {
                        links: population.links,
                        starts,
                        units,
                        owners,
                        counts,
                        deferred,
                    };

                    topology(&index, &economy)?;

                    Ok(economy)
                };

                let result = run();

                stop.check()?;

                Ok(result)
            })
            .map(Some)
    }
}

pub(super) fn topology(index: &Index, economy: &EconomyIr) -> Result<(), Issue> {
    let mut definitions = Map::new();
    let mut endpoints = Map::new();

    let fixed = economy
        .owners
        .iter()
        .flat_map(|(owner, o)| o.roles.iter().map(move |(role, r)| (owner, role, &r.mechanism, r.site)));

    let sampled = economy
        .deferred
        .iter()
        .flat_map(|(owner, o)| o.roles.iter().map(move |(role, id)| (owner, role, id, o.site)));

    for (owner, role, id, at) in fixed.chain(sampled) {
        if let std::collections::btree_map::Entry::Vacant(slot) = definitions.entry(id) {
            let node = index.node(id).ok_or_else(|| Issue::new(at, E::Unknown))?;

            slot.insert(millrace_binder::routine::endpoints(index, &id.module, node)?);
        }

        for (key, e) in &definitions[id] {
            endpoints.insert(format!("{owner}.{role}.{key}"), e.clone());
        }
    }

    millrace_type_checker::economy::topology(economy, &endpoints)
}
