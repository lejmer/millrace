//! Resolve the manifest against typed source declarations before lowering.
use crate::{Workspace, procedure};
use millrace_binder::{Index, routine::bind_activation};
use millrace_compilation::procedure::ProcedurePlan;
use millrace_diagnostics::dynamics::Fault;
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_expression_ir::dynamics::{ActionIr, CallIr, EffectIr, Posting, ReadIr};
use millrace_model_ir::dynamics::ScenarioIr;
use millrace_symbols::dynamics::Law;
use millrace_symbols::dynamics::{State, Value};

pub mod clocks;
mod columns;
mod demands;
pub mod deployment;
pub mod economy;
mod observation;
mod periods;
pub mod selection;
pub mod services;

use selection::{Projection, Selection};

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub experiment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<millrace_experiments::series::SeriesIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economy: Option<Selection>,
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
    /// One authenticated service route and outbound latency per command port.
    #[serde(default)]
    pub requests: Map<String, (u32, u64)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    pub posting: Posting,
    pub priority: Option<u32>,
    pub notice: Option<(u32, u64)>,
}

#[derive(Serialize)]
pub struct ContractScope {
    pub binding: usize,
    pub definition: SourceSpan,
    pub handler: SourceSpan,
    pub clauses: Vec<SourceSpan>,
}

pub struct Simulation {
    pub(crate) model_names: Map<String, String>,
    pub series: Option<millrace_experiments::series::Plan>,
    /// Obligations by installed kernel. Parallel routes can share a handler.
    pub contracts: Map<u32, ContractScope>,
    pub request_sites: Vec<SourceSpan>,
    /// Template paths. Join with the physical account owner for the member key.
    pub account_paths: Vec<String>,
    pub endpoints: Map<String, std::sync::Arc<millrace_model_ir::economy::EndpointIr>>,
    pub plan: DynamicPlan,
    pub units: Vec<String>,
    programs: Vec<ProcedurePlan>,
    kernels: Vec<RoutineKernelPlan>,
}

impl Simulation {
    /// Inclusive end of the first observation period, when the job has a grid.
    pub fn first_period_end(&self) -> Option<u64> {
        let period = self.series.as_ref()?.specification().period;

        self.plan.start.checked_add(period.checked_sub(1)?)
    }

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

pub fn diagnostic(site: SourceSpan, f: millrace_diagnostics::dynamics::Failure, running: bool) -> Issue {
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

        let experiment = job
            .experiment
            .take()
            .map(|name| {
                if job.series.is_some() || job.economy.as_ref().is_some_and(|s| s.metrics.is_some()) {
                    return Err(Issue::new(site, E::Duplicate));
                }

                let id = index.resolve(module, &name).ok_or_else(|| Issue::new(site, E::Unknown))?;
                let n = index.node(&id).ok_or_else(|| Issue::new(site, E::Missing))?;
                let bound = self.periodic(&index, &id.module, n, &|| false).unwrap()?;

                if job.economy.as_ref().and_then(|e| index.resolve(module, &e.scenario)).as_ref()
                    != Some(&bound.scenario)
                {
                    return Err(Issue::new(n.significant_span(), E::Inaccessible));
                }

                Ok(bound)
            })
            .transpose()?;

        let mut projection = if let Some(selection) = job.economy.take() {
            let economy = self
                .economy(module, &selection.scenario, &|| false)
                .unwrap()
                .ok_or_else(|| Issue::new(site, E::Unknown))?;

            Projection::resolve(
                self,
                module,
                &index,
                &mut job,
                economy.as_ref().as_ref().map_err(Clone::clone)?,
                selection,
                site,
            )?
        } else {
            Projection::default()
        };

        projection.experiment = experiment;

        self.compile_job(module, job, site, projection)
    }

    /// Build the same selection from resolved Rust authoring data.
    pub fn simulate_economy(
        &self,
        economy: &millrace_model_ir::economy::EconomyIr,
        scenario: ScenarioIr,
        selection: Selection,
        site: SourceSpan,
    ) -> Result<Simulation, Issue> {
        let index = self.index(&|| false).unwrap();
        let mut job = Job { scenario, ..Job::default() };
        let projection = Projection::resolve(self, "", &index, &mut job, economy, selection, site)?;

        self.compile_job("", job, site, projection)
    }

    fn compile_job(
        &self,
        module: &str,
        mut job: Job,
        site: SourceSpan,
        mut projection: Projection,
    ) -> Result<Simulation, Issue> {
        let index = self.index(&|| false).unwrap();
        let err = |f| Issue::new(site, E::Dynamics(f, false));
        let mut programs = vec![];
        let mut kernels = vec![];
        let mut owners = BTreeSet::new();
        let mut contracts = Map::new();

        if job.units.iter().collect::<BTreeSet<_>>().len() != job.units.len() {
            return Err(err(Fault::Duplicate));
        }

        let mut digest = Sha256::new().chain_update(b"millrace.source-actors.v1");

        for (_, s) in self.files() {
            digest.update((s.text().len() as u64).to_le_bytes());
            digest.update(s.text().as_bytes());
        }

        for (variant, role) in &projection.roles {
            let id = &variant.mechanism;

            for (name, target) in &variant.models {
                for part in [name.as_str(), target.module.as_ref(), target.name.as_ref()] {
                    digest.update((part.len() as u64).to_le_bytes());
                    digest.update(part.as_bytes());
                }
            }

            for part in [id.module.as_ref(), id.name.as_ref(), role.as_str()] {
                digest.update((part.len() as u64).to_le_bytes());
                digest.update(part.as_bytes());
            }
        }

        digest.update(bincode::serialize(&(&job.units, &job.bindings)).map_err(|_| err(Fault::Revision))?);
        job.scenario.kernel_revision = digest.finalize().into();

        if job.scenario.routes.iter().any(|r| r.call.is_some()) {
            return Err(err(Fault::Kernel));
        }

        let mut links = vec![];
        let mut published = Map::new();
        let mut cache = Map::new();

        for (i, binding) in job.bindings.iter_mut().enumerate() {
            let installation = projection.roles.get(i);

            if installation.is_none() && !owners.insert(binding.actor) {
                return Err(err(Fault::Duplicate));
            }

            let key = installation
                .map(|(variant, _)| variant.clone())
                .or_else(|| {
                    index
                        .resolve(module, &binding.declaration)
                        .map(|mechanism| selection::Variant { mechanism, models: Map::new() })
                })
                .ok_or_else(|| Issue::source(site, E::Unknown, &*binding.declaration))?;

            let id = &key.mechanism;
            let n = index.node(id).ok_or_else(|| err(Fault::Missing))?;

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

            if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(key.clone()) {
                let a = if let Some(a) = projection.definitions.remove(&key) {
                    a
                } else {
                    bind_activation(&index, id.clone(), n)?
                };

                let plan = procedure::compile(&a.computation.routines, n.significant_span())?;

                slot.insert((programs.len(), a));
                programs.push(plan);
            }

            let (program, a) = &cache[&key];

            let init = initialize(a, &programs[*program], n.significant_span(), params, false)?;

            let state_base = job.scenario.state.len() as u32;
            let first_kernel = kernels.len() as u32;

            let mut context = Layout {
                evidence: (job.series.is_some() || projection.experiment.is_some() || projection.metrics.is_some())
                    .then_some((i, n, &mut contracts)),
                clocks: &mut projection.clocks,
                timers: &mut projection.families.clocks,
                scenario: &mut job.scenario,
                units: &job.units,
                links: &mut links,
                published: &mut published,
                kernels: &mut kernels,
                routes: &projection.routes,
                sends: &projection.sends,
                role: installation.map(|(_, key)| key.as_str()),
                program: *program,
            };

            context
                .connect(binding, a, &init)
                .map_err(|f| Issue::new(n.significant_span(), E::Dynamics(f, false)))?;

            if !projection.columns.is_empty()
                && let Some((_, role)) = installation
            {
                columns::install(
                    &mut projection.columns,
                    &mut projection.families,
                    columns::Mount {
                        role,
                        owner: &job.scenario.actors[binding.actor as usize],
                        binding,
                        kernels: first_kernel..kernels.len() as u32,
                        state_base,
                        units: &job.units,
                    },
                    a,
                    &programs[*program],
                    init,
                )?;
            }
        }

        for (target, id) in projection.aliases {
            let routes = &mut job.scenario.routes;

            routes[id as usize].call = routes[target as usize].call.clone();

            let mut actions = routes[target as usize].actions.clone();

            actions.append(&mut routes[id as usize].actions);
            routes[id as usize].actions = actions;
        }

        let mut producers = Producers::index(&job.scenario, &job.bindings);

        for link in links {
            link.resolve(&mut job.scenario, &mut producers, &published)
                .map_err(|f| Issue::new(link.site, E::Dynamics(f, false)))?;
        }

        projection.clocks.finish().map_err(err)?;

        if !projection.columns.is_empty() {
            return Err(err(Fault::Missing));
        }

        let plan = millrace_compilation::dynamics::compile_families(job.scenario, projection.families)
            .map_err(|f| diagnostic(site, f, false))?;

        let mut request_sites = vec![];

        if let Some(metrics) = projection.metrics {
            job.series = Some(
                metrics
                    .resolve(&plan, &projection.account_paths, &projection.names)
                    .map_err(err)?,
            );
        }

        if let Some(experiment) = projection.experiment {
            request_sites = experiment.targets.iter().map(|t| t.site).collect();
            job.series = Some(periods::lower(&plan, &projection.account_paths, experiment)?);
        }

        let series = job
            .series
            .map(|ir| millrace_experiments::series::Plan::bind(&plan, ir))
            .transpose()
            .map_err(err)?;

        Ok(Simulation {
            model_names: projection.model_names,
            series,
            contracts,
            request_sites,
            plan,
            units: job.units,
            programs,
            kernels,
            endpoints: projection.endpoints,
            account_paths: projection.account_paths,
        })
    }
}

struct Layout<'a> {
    evidence: Option<(usize, SyntaxNode<'a>, &'a mut Map<u32, ContractScope>)>,
    clocks: &'a mut clocks::Settings,
    timers: &'a mut Vec<millrace_symbols::clocks::Clock>,
    routes: &'a Map<String, u32>,
    sends: &'a Map<String, Vec<(u32, u64)>>,
    role: Option<&'a str>,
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

        if s.actors.get(b.actor as usize).is_none()
            || self.role.is_none() && b.schedules.len() != a.handlers.iter().filter(|h| h.minute.is_some()).count()
        {
            return Err(Fault::Missing);
        }

        let mut inputs = vec![];
        let mut states = Map::new();
        let mut triggers = Map::new();
        let mut accounts = Map::new();
        let owner = s.actors[b.actor as usize].as_str().to_owned();
        let endpoint = |port: &str| format!("{}.{}.{port}", owner, self.role.unwrap_or_default());

        for p in &a.boundaries {
            // Nested model samples reserve private draw ports interleaved
            // with these public boundaries. Keep the original slot numbers
            // so that a later state, trigger or input reads its own value.
            let gap = a.computation.routines.ports.get(inputs.len()..p.first).ok_or(Fault::Kernel)?;

            for ty in gap {
                inputs.push((boundary_kind(ty, self.units)?, None));
            }

            let fields = p
                .fields
                .iter()
                .map(|t| boundary_kind(t, self.units))
                .collect::<Result<Vec<_>, _>>()?;

            let read = match &p.role {
                Role::Trigger(event) => {
                    let route = if self.role.is_some() {
                        self.routes.get(&endpoint(&p.name)).copied()
                    } else {
                        b.route
                    }
                    .ok_or(Fault::Missing)?;

                    let r = s.routes.get(route as usize).ok_or(Fault::Missing)?;

                    if r.event != *event || r.fields != fields {
                        return Err(Fault::Type);
                    }

                    triggers.insert(p.name.as_str(), (route, p.first..p.first + p.width));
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
                            delay: delay.ticks(s.ticks_per_second).ok_or(Fault::InvalidTime)?,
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
                        name: self.role.map_or_else(|| p.name.clone(), |role| format!("{role}.{}", p.name)),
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
                Role::AccountRead { port, available } => {
                    let slot = *accounts.get(port).ok_or(Fault::Access)?;

                    if *available {
                        ReadIr::Available(slot)
                    } else {
                        ReadIr::Balance(slot)
                    }
                }
                Role::Input => b.inputs.remove(&p.name).ok_or(Fault::Missing)?,
                Role::Parameter => {
                    let v = if let Some(Value::Account(slot)) = b.parameters.get(&p.name) {
                        let value = Value::Account(*slot);

                        if value.kind(&s.accounts) != Some(fields[0]) {
                            return Err(Fault::Type);
                        }

                        value
                    } else {
                        external(init.values[p.first].as_ref().ok_or(Fault::Missing)?, fields[0])?
                    };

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

            if let ReadIr::Literal(Value::Account(slot)) = read {
                accounts.insert(p.name.clone(), slot);
            }

            inputs.push((fields[0], Some(read)));
        }

        if !b.inputs.is_empty() || !b.observations.is_empty() {
            return Err(Fault::Duplicate);
        }

        let mut requests = Map::new();

        for (port, &(target, delay)) in &b.requests {
            let output = a.endpoints.get(port).ok_or(Fault::Missing)?;
            let route = s.routes.get(target as usize).ok_or(Fault::Missing)?;

            if self.role.is_some()
                || !output.command
                || !output.outgoing
                || route.source != b.actor
                || route.event != output.event.qualified()
                || !route.actions.iter().any(|a| {
                    matches!(
                        a.effect,
                        EffectIr::Market(millrace_expression_ir::market::MarketOpIr::Invoke { .. })
                    )
                })
            {
                return Err(Fault::Access);
            }

            requests.insert(port.as_str(), vec![(target, delay)]);
        }

        let mut transfers = b.transfers.iter();

        let mut schedules = b.schedules.iter();
        let mut repetitions = Map::new();

        for h in &a.handlers {
            let mut ports = inputs.clone();

            for (key, (_, range)) in &triggers {
                if h.clock.is_some() || h.minute.is_some() || h.inbox.as_deref().is_some_and(|n| n != *key) {
                    for slot in &mut ports[range.clone()] {
                        slot.1 = None;
                    }
                }
            }

            let target = if h.clock.is_some() || self.role.is_some() && h.minute.is_some() {
                let role = self.role.ok_or(Fault::Unresolved)?;

                self.clocks.install(
                    clocks::Mount {
                        scenario: s,
                        repetitions: &mut repetitions,
                        role,
                        actor: b.actor,
                        program: self.program,
                        activation: a,
                        kernels: self.kernels,
                        timers: self.timers,
                    },
                    h,
                )?
            } else if let Some(minute) = h.minute {
                let target = *schedules.next().ok_or(Fault::Missing)?;

                if !s.calendars.iter().any(|c| c.route == target && c.minute == minute) {
                    return Err(Fault::Calendar);
                }

                target
            } else if let Some(key) = &h.inbox {
                if self.role.is_none() {
                    return Err(Fault::Missing);
                }

                triggers.get(key.as_str()).ok_or(Fault::Missing)?.0
            } else if let Some(r) = b.route {
                r
            } else if triggers.is_empty() && b.outputs.is_empty() {
                continue;
            } else {
                return Err(Fault::Missing);
            };

            let route = s.routes.get_mut(target as usize).ok_or(Fault::Missing)?;

            if route.recipient != b.actor || route.call.is_some() {
                return Err(Fault::Access);
            }

            let published = if h.minute.is_none() && h.clock.is_none() {
                b.outputs.as_slice()
            } else {
                &[]
            };

            let results = demands::lower(self.program, a, h, self.units, published)?;
            let result = |i: usize| ReadIr::Result(results.slots[i].start as u32);

            for (site, (guard, p)) in h.effects.iter().enumerate() {
                let when = guard.map(result);

                let effect = match p {
                    ProposalIr::Send { port, value, .. } => {
                        let destinations = requests
                            .get(port.as_str())
                            .or_else(|| self.sends.get(&endpoint(port)))
                            .ok_or(Fault::Missing)?;

                        for &(route_id, delay) in destinations {
                            route.actions.push(ActionIr {
                                key: site as u64,
                                when,
                                effect: EffectIr::Send {
                                    route: route_id,
                                    delay,
                                    fields: results.slots[*value].clone().map(|j| ReadIr::Result(j as u32)).collect(),
                                },
                            });
                        }

                        continue;
                    }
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

                route.actions.push(ActionIr { key: 0, when, effect });
            }

            for (i, name) in published.iter().enumerate() {
                let slot = results.slots[h.entries.len() + i].start as u32;

                if self.published.insert((b.actor, name.clone()), slot).is_some() {
                    return Err(Fault::Duplicate);
                }

                route.actions.push(EffectIr::Record(ReadIr::Result(slot)).into());
            }

            let kernel = self.kernels.len() as u32;
            let outputs = results.plan.outputs.clone();

            if let Some((binding, n, out)) = &mut self.evidence {
                use millrace_syntax::Kind as K;

                let definition = n.significant_span();
                let handler = h.site.unwrap_or(definition);

                let clauses: Vec<_> = n
                    .parts()
                    .chain(
                        n.parts()
                            .filter(|x| handler != definition && x.significant_span() == handler)
                            .flat_map(|x| x.parts()),
                    )
                    .filter(|x| matches!(x.kind(), K::Guard | K::Contract | K::Premise))
                    .map(|x| x.significant_span())
                    .collect();

                if !clauses.is_empty() {
                    out.insert(kernel, ContractScope { binding: *binding, definition, handler, clauses });
                }
            }

            self.kernels.push(results.plan);

            route.call = Some(CallIr {
                kernel,
                inputs: ports,
                outputs,
                captured: a.guards.len() + h.captures.len(),
            });
        }

        if transfers.next().is_some() {
            return Err(Fault::Missing);
        }

        Ok(())
    }
}
