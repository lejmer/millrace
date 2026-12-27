//! Evaluate creation in key order. All lanes reuse one VM and parameter
//! frame. The first member supplies the template's ordinary fixed values.
use super::super::{Number, Projection};
use super::*;
use millrace_model_ir::economy::{CreationLaw, SampleIr, SampleTransform};
use millrace_stochastic::{Address, Stream};
use millrace_symbols::dynamics::{MemberDomain, Realisation};
use sha2::{Digest, Sha256};

fn identity(scope: &str, name: &str) -> u64 {
    let digest = Sha256::new()
        .chain_update(scope)
        .chain_update([0])
        .chain_update(name)
        .finalize();

    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

/// A transform can depend on earlier draws. A fixed transform is checked
/// during selection analysis, even for an empty family.
enum Transform {
    Bernoulli(f64),
    Pick(Data, Data, f64),
    UniformInt(i64, i64),
}

impl Transform {
    fn checked(law: CreationLaw, sample: &SampleIr, args: &[Data]) -> Result<Self, Issue> {
        use Data::Num;
        use Number::{Int, Real};

        let probability = |p: &f64| (0.0..=1.0).contains(p);

        match (law, args) {
            (CreationLaw::Bernoulli, [Num(Real(p))]) if probability(p) => Ok(Self::Bernoulli(*p)),
            (CreationLaw::Pick, [low, high, Num(Real(p))]) if probability(p) => {
                Ok(Self::Pick(low.clone(), high.clone(), *p))
            }
            (CreationLaw::UniformInt, [Num(Int(lo)), Num(Int(hi))]) if lo <= hi => Ok(Self::UniformInt(*lo, *hi)),
            _ => Err(Issue::new(sample.site, E::Domain)),
        }
    }

    fn draw(&self, stream: Stream, key: u64, site: SourceSpan) -> Result<Data, Issue> {
        let open = || stream.open(Address { occurrence: key, purpose: 0 });

        match self {
            Self::Bernoulli(p) => Ok(Data::Bool(open() < *p)),
            Self::Pick(low, high, p) => Ok(if open() < *p {
                high.clone()
            } else {
                low.clone()
            }),
            Self::UniformInt(lo, hi) => Ok(Data::Num(Number::Int(
                stream.inclusive(key, *lo, *hi).map_err(|_| Issue::new(site, E::Domain))?,
            ))),
        }
    }
}

fn arguments(setup: &mut Initializer<'_>, sample: &SampleIr) -> Result<Option<Transform>, Issue> {
    let SampleTransform::Builtin { law, arguments } = &sample.transform else {
        return Ok(None);
    };

    match setup.vm.activate_into(arguments, &setup.ports, &mut setup.results) {
        Ok(()) => Transform::checked(*law, sample, &setup.results).map(Some),
        Err(e) if matches!(e.cause, millrace_vm::procedure::Cause::MissingPort(_)) => Ok(None),
        Err(e) => Err(procedure::failure(e, sample.site)),
    }
}

pub(super) fn fixed_arguments(setup: &mut Initializer<'_>, sample: &SampleIr) -> Result<(), Issue> {
    arguments(setup, sample).map(|_| ())
}

struct Draw<'a> {
    port: usize,
    sample: &'a SampleIr,
    stream: Stream,
    components: Box<[Stream]>,
    fixed: Option<Transform>,
    broadcast: Option<Data>,
}

impl Draw<'_> {
    fn evaluate(&self, setup: &mut Initializer<'_>, key: u64) -> Result<Data, Issue> {
        if let Some(value) = &self.broadcast {
            return Ok(value.clone());
        }

        let key = if self.sample.shared.is_some() {
            0
        } else {
            key
        };

        if let SampleTransform::Function { entry, inputs } = &self.sample.transform {
            for (input, stream) in inputs.iter().zip(&self.components) {
                let value = stream
                    .primitive(key, input.primitive)
                    .map_err(|_| Issue::new(input.site, E::Domain))?;

                setup.ports[input.port] = Some(millrace_vm::dynamics::internal(value));
            }

            setup
                .vm
                .activate_into(&[*entry], &setup.ports, &mut setup.results)
                .map_err(|e| procedure::failure(e, self.sample.site))?;

            return setup.results.pop().ok_or_else(|| Issue::new(self.sample.site, E::Missing));
        }

        if let Some(law) = &self.fixed {
            return law.draw(self.stream, key, self.sample.site);
        }

        arguments(setup, self.sample)?
            .ok_or_else(|| Issue::new(self.sample.site, E::Missing))?
            .draw(self.stream, key, self.sample.site)
    }
}

pub(in crate::dynamics) fn materialize(
    workspace: &Workspace,
    index: &Index,
    economy: &mut EconomyIr,
    mut rosters: Map<String, Vec<u64>>,
    root: Realisation,
    result: &mut Projection,
    site: SourceSpan,
) -> Result<(), Issue> {
    let mut domains = Map::new();
    let mut total = 0u64;

    for (name, &count) in &economy.counts {
        if !economy.owners.contains_key(name) && !economy.deferred.contains_key(name) {
            return Err(Issue::new(site, E::Unknown));
        }

        total += count as u64;

        if total > millrace_model_ir::economy::MAX_MEMBERS {
            return Err(Issue::new(site, E::ResourceLimit));
        }

        let mut keys = Vec::new();

        if let Some(mut roster) = rosters.remove(name) {
            if roster.len() != count as usize {
                return Err(Issue::source(site, E::InvalidCall, name));
            }

            roster.sort_unstable();

            if roster.windows(2).any(|p| p[0] == p[1]) {
                return Err(Issue::source(site, E::Duplicate, name));
            }

            keys = roster;
        }

        domains.insert(name.clone(), MemberDomain { count, keys });
    }

    if !rosters.is_empty() {
        return Err(Issue::new(site, E::Unknown));
    }

    economy.owners.retain(|name, _| economy.counts.get(name) != Some(&0));

    for (name, owner) in std::mem::take(&mut economy.deferred) {
        let domain = domains.get(&name);
        let count = domain.map_or(1, |d| d.count);

        if count == 0 {
            continue;
        }

        let cached = workspace.actor(index, owner.definition.clone(), &|| false).unwrap();
        let actor = cached.as_ref().as_ref().map_err(Clone::clone)?;
        let ir = &actor.ir;
        let config = &ir.creation;
        let mut setup = Initializer::prepare(config, &actor.plan, owner.site)?;
        let failure = |e| procedure::failure(e, owner.site);
        let qualified = owner.definition.qualified();

        setup.bind(|name| owner.arguments.get(name).cloned(), &ir.samples, owner.site)?;

        let mut samples = Vec::new();

        for sample in &ir.samples {
            let (scope, key) = match &sample.shared {
                Some(group) => (identity(&qualified, ""), identity("group", group)),
                None => (identity(&qualified, &name), identity("site", &sample.name)),
            };

            let stream = Stream::creation(root, scope, key, sample.shared.is_some());
            let fixed = arguments(&mut setup, sample)?;

            let broadcast = if sample.shared.is_some() {
                fixed.as_ref().map(|t| t.draw(stream, 0, sample.site)).transpose()?
            } else {
                None
            };

            let components = match &sample.transform {
                SampleTransform::Function { inputs, .. } => inputs
                    .iter()
                    .map(|input| {
                        let component = Sha256::new()
                            .chain_update(key.to_le_bytes())
                            .chain_update(input.name.as_bytes())
                            .finalize();

                        Stream::creation(
                            root,
                            scope,
                            u64::from_le_bytes(component[..8].try_into().unwrap()),
                            sample.shared.is_some(),
                        )
                    })
                    .collect(),
                _ => Box::default(),
            };

            samples.push(Draw {
                components,
                port: config.ports[&sample.name].0,
                sample,
                stream,
                fixed,
                broadcast,
            });
        }

        result.families.sampled = true;

        let mut columns = Vec::new();

        let mut column = |path: String, i: usize, opening: bool| -> Result<(), Issue> {
            let ty = &config.computation.routines.entries[config.demands[i]].result;
            let kind = boundary_kind(ty, &economy.units).map_err(|_| Issue::new(owner.site, E::TypeMismatch))?;

            columns.push((path, i, kind, opening, Vec::new()));

            Ok(())
        };

        for (res, r) in &ir.resources {
            column(format!("{name}.{res}"), r.opening, true)?
        }

        for (role, r) in &ir.roles {
            for (port, (arg, _)) in &r.arguments {
                if let Argument::Fixed(i) = arg {
                    let path = format!("{name}.{role}.{port}");

                    // Compression describes storage. Legality of an intervention
                    // follows the creation expression, even for one member.
                    let inputs = millrace_dependency_analysis::coefficient::ports(
                        &config.computation.routines,
                        config.demands[*i],
                    )
                    .ok_or_else(|| Issue::new(owner.site, E::Missing))?;

                    if samples.iter().any(|sample| inputs.binary_search(&sample.port).is_ok()) {
                        result.sampled_arguments.insert(path.clone());
                    }

                    column(path, *i, false)?
                }
            }
        }

        for lane in 0..count {
            let key = domain.map_or(0, |d| d.key(lane));

            for draw in &samples {
                setup.ports[draw.port] = Some(draw.evaluate(&mut setup, key)?);
            }

            setup
                .vm
                .activate_into(&setup.entries, &setup.ports, &mut setup.results)
                .map_err(failure)?;

            let values = &setup.results[1..setup.results.len() - 1];

            if lane == 0 {
                economy.owners.insert(
                    name.clone(),
                    instantiate(ir, owner.definition.clone(), values, &economy.units, owner.site)?,
                );
            }

            for (_, i, kind, opening, col) in &mut columns {
                let value = external(&values[*i], *kind).map_err(|_| Issue::new(owner.site, E::TypeMismatch))?;

                if *opening && !matches!(value, Value::Money { minor: 0.., .. }) {
                    return Err(Issue::new(owner.site, E::Domain));
                }

                // Keep one value until the first deviation from the broadcast.
                if col.is_empty() || col.len() > 1 || col[0] != value {
                    if col.len() == 1 {
                        col.reserve_exact(count as usize - 1);
                        col.resize(lane as usize, col[0]);
                    }

                    col.push(value);
                }
            }
        }

        for (path, _, _, _, col) in columns {
            if col.len() > 1 {
                result.columns.insert(path, col);
            }
        }
    }

    for (i, key) in economy.owners.keys().enumerate() {
        if let Some(domain) = domains.remove(key) {
            result.families.domains.insert(i as u32, domain);
        }
    }

    Ok(())
}
