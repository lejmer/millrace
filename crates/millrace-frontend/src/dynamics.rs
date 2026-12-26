//! Resolve the manifest against typed source declarations before lowering.
use crate::{Workspace, procedure};
use millrace::dynamics::Law;
use millrace::dynamics::{
    ActionIr, CallIr, DynamicPlan, EffectIr, Fault, Posting, ReadIr, ScenarioIr, State, Value, compile_scenario,
};
use millrace_binder::{Index, routine::bind_activation};
use millrace_compilation::procedure::ProcedurePlan;
use millrace_diagnostics::{Issue, IssueKind as E};

mod observation;

use millrace_execution_ir::dynamics::RoutineKernelPlan;
use millrace_expression_ir::routine::Data;
use millrace_model_ir::dynamics::{ActivationIr, ProposalIr, Role};
use millrace_numerics::Number;
use millrace_source::SourceSpan;
use millrace_symbols::Type;
use millrace_syntax::SyntaxNode;
use millrace_vm::dynamics::{Machines, external, internal};
use millrace_vm::procedure::{Limits, Machine};
use observation::{ObservationLink, Producers};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap as Map, BTreeSet};

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub scenario: ScenarioIr,
    #[serde(default)]
    pub units: Vec<String>,
    #[serde(default)]
    pub bindings: Vec<Binding>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub actor: u32,
    pub declaration: String,
    pub route: Option<u32>,
    #[serde(default)]
    pub schedules: Vec<u32>,
    #[serde(default)]
    pub parameters: Map<String, Value>,
    #[serde(default)]
    pub inputs: Map<String, ReadIr>,
    #[serde(default)]
    pub observations: Map<String, u32>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub transfers: Vec<Settlement>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    pub posting: Posting,
    pub priority: Option<u32>,
    pub notice: Option<(u32, u64)>,
}

pub struct Simulation {
    pub plan: DynamicPlan,
    pub units: Vec<String>,
    programs: Vec<ProcedurePlan>,
    kernels: Vec<RoutineKernelPlan>,
}

impl Simulation {
    pub fn prepare(&self) -> Result<Machines<'_>, Fault> {
        Machines::prepare(self.plan.kernel_revision, &self.programs, &self.kernels)
    }
}

struct Initialized {
    values: Vec<Option<Data>>,
    drivers: Map<usize, Law>,
}

fn initialize(
    a: &ActivationIr,
    plan: &ProcedurePlan,
    site: SourceSpan,
    mut params: Map<String, Data>,
    checking: bool,
) -> Result<Initialized, Issue> {
    let mut vm = Machine::prepare(plan, Limits::default()).ok_or_else(|| Issue::new(site, E::ResourceLimit))?;
    let mut values = vec![None; a.computation.routines.ports.len()];
    let mut drivers = Map::new();

    for port in &a.boundaries {
        if matches!(port.role, Role::Parameter) {
            if port.width != 1 {
                return Err(Issue::new(port.site, E::Unsupported));
            }

            values[port.first] = if let Some(v) = params.remove(&port.name) {
                Some(v)
            } else if let Some(&i) = a.defaults.get(&port.name) {
                vm.activate(&[i], &values).map_err(|e| procedure::failure(e, port.site))?.pop()
            } else if checking {
                None
            } else {
                return Err(Issue::new(port.site, E::Missing));
            };
        }
    }

    if !params.is_empty() {
        return Err(Issue::new(site, E::Unknown));
    }

    for (i, entries) in &a.initial {
        let port = &a.boundaries[*i];

        let mut result = match vm.activate(entries, &values) {
            Ok(v) => v,
            Err(e) if checking && matches!(e.cause, millrace_vm::procedure::Cause::MissingPort(_)) => continue,
            Err(e) => return Err(procedure::failure(e, port.site)),
        };

        if matches!(port.role, Role::State) {
            if port.width != 1 {
                return Err(Issue::new(port.site, E::Unsupported));
            }

            values[port.first] = result.pop();
        } else if let [
            Data::Num(Number::Real(lower)),
            Data::Num(Number::Real(upper)),
        ] = result.as_slice()
        {
            let law = Law::UniformOpen { lower: *lower, upper: *upper };

            millrace_stochastic::validate_uniform(*lower, *upper).map_err(|_| Issue::new(port.site, E::Domain))?;
            drivers.insert(port.first, law);
        } else {
            return Err(Issue::new(port.site, E::TypeMismatch));
        }
    }

    Ok(Initialized { values, drivers })
}

pub(crate) fn check(index: &Index, module: &str, d: SyntaxNode<'_>) -> Result<(), Issue> {
    let site = d.significant_span();

    let id = index
        .resolve(module, d.name().unwrap().text())
        .ok_or_else(|| Issue::new(site, E::Missing))?;

    let a = bind_activation(index, id, d)?;
    let plan = procedure::compile(&a.computation.routines, site)?;

    initialize(&a, &plan, site, Map::new(), true)?;

    Ok(())
}

use millrace_type_checker::dynamics::boundary_kind;

pub fn diagnostic(site: SourceSpan, f: millrace::dynamics::Failure, running: bool) -> Issue {
    let mut info = format!("t=({}, {}), seq={}", f.time.tick, f.time.batch, f.sequence);

    if let Some(i) = f.route {
        info.push_str(&format!(", route={i}"))
    }

    if let Some(edge) = f.link {
        info.push_str(&format!(", link={}, {} -> {}", edge.key, edge.source, edge.destination));
    }

    if let Some(i) = f.delivery {
        info.push_str(&format!(", id={i}"))
    }

    Issue::source(site, E::Dynamics(f.fault, running), info)
}

impl Workspace {
    /// Reconstruct the authored layout only for a debugger requesting a call.
    pub fn activation_ports(
        &self,
        module: &str,
        declaration: &str,
    ) -> Option<Vec<millrace_model_ir::dynamics::BoundaryIr>> {
        let index = self.index(&|| false).ok()?;
        let id = index.resolve(module, declaration)?;
        let node = index.node(&id)?;

        Some(bind_activation(&index, id, node).ok()?.boundaries)
    }

    /// Recover display scales for manifest unit identities from the same
    /// typed declarations used by the source binder. External units can be
    /// absent from source, in which case callers must keep storage values.
    pub fn unit_scales(&self, units: &[String]) -> Vec<Option<u8>> {
        let index = self.index(&|| false).unwrap();
        let mut types = millrace_binder::Types::new(&index);

        units
            .iter()
            .map(|name| {
                let (module, local) = name.rsplit_once('.')?;

                let id = index.resolve(module, local)?;
                let node = index.node(&id)?;

                if node.kind() != millrace_syntax::Kind::Unit {
                    return None;
                }

                match types.instantiate(&id, vec![], node).ok()? {
                    Type::Unit(b) if b.identity.as_ref() == name => Some(b.scale),
                    _ => None,
                }
            })
            .collect()
    }

    pub fn simulation(&self, module: &str, mut job: Job, site: SourceSpan) -> Result<Simulation, Issue> {
        let index = self.index(&|| false).unwrap();
        let err = |f| Issue::new(site, E::Dynamics(f, false));
        let mut programs = vec![];
        let mut kernels = vec![];
        let mut owners = BTreeSet::new();

        if job.units.iter().collect::<BTreeSet<_>>().len() != job.units.len() {
            return Err(err(Fault::Duplicate));
        }

        let mut digest = Sha256::new().chain_update(b"millrace.source-actors.v1");

        for (_, s) in self.files() {
            digest.update((s.text().len() as u64).to_le_bytes());
            digest.update(s.text().as_bytes());
        }

        digest.update(bincode::serialize(&(&job.units, &job.bindings)).map_err(|_| err(Fault::Revision))?);
        job.scenario.kernel_revision = digest.finalize().into();

        if job.scenario.routes.iter().any(|r| r.call.is_some()) {
            return Err(err(Fault::Kernel));
        }

        let mut links = vec![];
        let mut published = Map::new();
        let mut cache = Map::new();

        for binding in &mut job.bindings {
            if !owners.insert(binding.actor) {
                return Err(err(Fault::Duplicate));
            }

            let id = index
                .resolve(module, &binding.declaration)
                .ok_or_else(|| Issue::source(site, E::Unknown, &*binding.declaration))?;

            let n = index.node(&id).ok_or_else(|| err(Fault::Missing))?;

            for v in binding.parameters.values() {
                v.kind(&job.scenario.accounts).ok_or_else(|| err(Fault::Type))?;

                if let Value::Account(i) = *v
                    && !job
                        .scenario
                        .market
                        .provider
                        .as_ref()
                        .and_then(|p| p.issues.get(i as usize))
                        .is_some_and(|g| g.live(job.scenario.start))
                {
                    return Err(err(Fault::Provider));
                }
            }

            let params = binding.parameters.iter().map(|(k, &v)| (k.clone(), internal(v))).collect();
            let key = id.clone();

            if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(id.clone()) {
                let a = bind_activation(&index, id, n)?;
                let plan = procedure::compile(&a.computation.routines, n.significant_span())?;

                slot.insert((programs.len(), a));
                programs.push(plan);
            }

            let (program, a) = &cache[&key];

            let init = initialize(a, &programs[*program], n.significant_span(), params, false)?;

            let mut context = Layout {
                scenario: &mut job.scenario,
                units: &job.units,
                links: &mut links,
                published: &mut published,
                kernels: &mut kernels,
                program: *program,
            };

            context
                .connect(binding, a, &init)
                .map_err(|f| Issue::new(n.significant_span(), E::Dynamics(f, false)))?;
        }

        let mut producers = Producers::index(&job.scenario, &job.bindings);

        for link in links {
            link.resolve(&mut job.scenario, &mut producers, &published)
                .map_err(|f| Issue::new(link.site, E::Dynamics(f, false)))?;
        }

        let plan = compile_scenario(job.scenario).map_err(|f| diagnostic(site, f, false))?;

        Ok(Simulation { plan, units: job.units, programs, kernels })
    }
}

struct Layout<'a> {
    scenario: &'a mut ScenarioIr,
    units: &'a [String],
    links: &'a mut Vec<ObservationLink>,
    published: &'a mut Map<(u32, String), u32>,
    kernels: &'a mut Vec<RoutineKernelPlan>,
    program: usize,
}

impl Layout<'_> {
    fn connect(&mut self, b: &mut Binding, a: &ActivationIr, init: &Initialized) -> Result<(), Fault> {
        let s = &mut self.scenario;

        if s.actors.get(b.actor as usize).is_none() || b.schedules.len() + 1 != a.handlers.len() {
            return Err(Fault::Missing);
        }

        let mut inputs = vec![];
        let mut states = Map::new();
        let mut trigger = None;

        for p in &a.boundaries {
            let fields = p
                .fields
                .iter()
                .map(|t| boundary_kind(t, self.units))
                .collect::<Result<Vec<_>, _>>()?;

            let read = match &p.role {
                Role::Trigger(event) => {
                    let r = s.routes.get(b.route.ok_or(Fault::Missing)? as usize).ok_or(Fault::Missing)?;

                    if r.event != *event || r.fields != fields {
                        return Err(Fault::Type);
                    }

                    trigger = Some(p.first..p.first + p.width);
                    inputs.extend(fields.into_iter().enumerate().map(|(i, k)| (k, Some(ReadIr::Field(i as u32)))));
                    continue;
                }
                Role::Observation { source, delay } => {
                    let route = b.observations.remove(&p.name).ok_or(Fault::Missing)?;
                    let r = s.routes.get(route as usize).ok_or(Fault::Missing)?;

                    if r.recipient != b.actor || r.fields != fields {
                        return Err(Fault::Access);
                    }

                    if let Type::Nominal(name, _) = &p.ty
                        && name.as_ref() != r.event
                    {
                        return Err(Fault::Type);
                    }

                    if let Some(key) = source {
                        self.links.push(ObservationLink {
                            key: key.clone(),
                            route,
                            delay: delay.checked_mul(s.ticks_per_second.into()).ok_or(Fault::InvalidTime)?,
                            site: p.site,
                        });
                    }

                    inputs.extend(
                        fields
                            .into_iter()
                            .enumerate()
                            .map(|(i, k)| (k, Some(ReadIr::Visible { route, field: i as u32 }))),
                    );

                    continue;
                }
                Role::State => {
                    let slot = s.state.len() as u32;

                    s.state.push(State {
                        owner: b.actor,
                        name: p.name.clone(),
                        initial: external(init.values[p.first].as_ref().ok_or(Fault::Missing)?, fields[0])?,
                    });

                    states.insert(&p.name, slot);

                    ReadIr::State(slot)
                }
                Role::UniformOpen => {
                    let law = init.drivers.get(&p.first).ok_or(Fault::Unresolved)?;

                    let mut drivers = s
                        .drivers
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| d.name == p.name && d.owner == b.actor);

                    let (i, d) = drivers.next().ok_or(Fault::Unresolved)?;

                    if drivers.next().is_some() || d.law != *law {
                        return Err(Fault::Incompatible);
                    }

                    ReadIr::Draw(i as u32)
                }
                Role::Input => b.inputs.remove(&p.name).ok_or(Fault::Missing)?,
                Role::Parameter => {
                    let v = external(init.values[p.first].as_ref().ok_or(Fault::Missing)?, fields[0])?;

                    if b.parameters.get(&p.name).is_some_and(|p| match (*p, v) {
                        (
                            Value::Ratio { numerator: a, denominator: b },
                            Value::Ratio { numerator: c, denominator: d },
                        ) => i128::from(a) * i128::from(d) != i128::from(b) * i128::from(c),
                        _ => *p != v,
                    }) {
                        return Err(Fault::Type);
                    }

                    ReadIr::Literal(v)
                }
            };

            if fields.len() != 1 {
                return Err(Fault::Type);
            }

            inputs.push((fields[0], Some(read)));
        }

        if !b.inputs.is_empty() || !b.observations.is_empty() {
            return Err(Fault::Duplicate);
        }

        let mut transfers = b.transfers.iter();

        for (i, h) in a.handlers.iter().enumerate() {
            let mut ports = inputs.clone();

            let target = if let Some(minute) = h.minute {
                let target = b.schedules[i - 1];

                if !s.calendars.iter().any(|c| c.route == target && c.minute == minute) {
                    return Err(Fault::Calendar);
                }

                if let Some(range) = trigger.clone() {
                    for slot in &mut ports[range] {
                        slot.1 = None;
                    }
                }

                target
            } else if let Some(r) = b.route {
                r
            } else if trigger.is_none() && b.outputs.is_empty() {
                continue;
            } else {
                return Err(Fault::Missing);
            };

            let route = s.routes.get_mut(target as usize).ok_or(Fault::Missing)?;

            if route.recipient != b.actor || route.call.is_some() {
                return Err(Fault::Access);
            }

            let mut entries = vec![a.computation.before];

            entries.extend(&h.entries);

            let result = |i: usize| ReadIr::Result(i as u32);

            for p in &h.effects {
                let effect = match p {
                    ProposalIr::Next(key, i) => EffectIr::Next { slot: states[key], value: result(*i) },
                    ProposalIr::Check(i) => EffectIr::Check(result(*i)),
                    ProposalIr::Transfer { from, to, amount } => {
                        let policy = transfers.next();

                        EffectIr::Transfer {
                            from: result(*from),
                            to: result(*to),
                            amount: result(*amount),
                            posting: policy.map_or(Posting::Payment, |p| p.posting),
                            priority: policy.and_then(|p| p.priority),
                            notice: policy.and_then(|p| p.notice),
                        }
                    }
                };

                route.actions.push(ActionIr::from(effect));
            }

            if h.minute.is_none() {
                for name in &b.outputs {
                    if self
                        .published
                        .insert((b.actor, name.clone()), (entries.len() - 1) as u32)
                        .is_some()
                    {
                        return Err(Fault::Duplicate);
                    }

                    route.actions.push(EffectIr::Record(result(entries.len() - 1)).into());
                    entries.push(*a.outputs.get(name).ok_or(Fault::Missing)?);
                }
            }

            entries.extend(a.guards.clone());

            let outputs = entries[1..]
                .iter()
                .map(|&id| boundary_kind(&a.computation.routines.entries[id].result, self.units))
                .collect::<Result<Vec<_>, _>>()?;

            let kernel = self.kernels.len() as u32;

            self.kernels.push(RoutineKernelPlan {
                program: self.program,
                entries,
                after: a.computation.after,
                outputs: outputs.clone(),
            });

            route.call = Some(CallIr {
                kernel,
                inputs: ports,
                outputs,
                captured: a.guards.len(),
            });
        }

        if transfers.next().is_some() {
            return Err(Fault::Missing);
        }

        Ok(())
    }
}
