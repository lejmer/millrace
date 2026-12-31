use super::{DynamicPlan, E, Index, Issue, SourceSpan, SyntaxNode, Workspace};
use millrace_base::{Cancellation, Cancelled};
use millrace_binder::series::{Projection, records, resolve};
use millrace_experiments::series::{Audience, Request, SeriesIr, Source};
use millrace_symbols::Symbol;

pub(super) struct Target {
    path: String,
    owner: String,
    source: Projection,
    pub site: SourceSpan,
}

pub(crate) struct Experiment {
    pub(super) scenario: Symbol,
    pub(super) targets: Vec<Target>,
    name: String,
    nanos: u128,
}

impl Workspace {
    pub(crate) fn periodic(
        &self,
        index: &Index,
        module: &str,
        root: SyntaxNode<'_>,
        c: &dyn Cancellation,
    ) -> Result<Result<Experiment, Issue>, Cancelled> {
        let spec = match records(root) {
            Ok(s) => s,
            Err(e) => return Ok(Err(e)),
        };

        let bad = |site| Issue::new(site, E::Unknown);

        let Some(scenario) = index.resolve(module, &spec.scenario) else {
            return Ok(Err(bad(root.significant_span())));
        };

        let Some(result) = self.economy(module, &spec.scenario, c)? else {
            return Ok(Err(bad(root.significant_span())));
        };

        let economy = match result.as_ref() {
            Ok(e) => e,
            Err(e) => return Ok(Err(e.clone())),
        };

        let mut targets = vec![];

        for (path, n) in spec.records {
            c.check()?;

            let site = n.significant_span();

            let Some((owner, tail)) = path.split_once('.') else {
                return Ok(Err(bad(site)));
            };

            let Some(id) = economy
                .owners
                .get(owner)
                .map(|o| &o.definition)
                .or_else(|| economy.deferred.get(owner).map(|o| &o.definition))
            else {
                return Ok(Err(bad(site)));
            };

            let actor = self.actor(index, id.clone(), c)?;

            let bound = actor
                .as_ref()
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|a| resolve(index, &a.ir, tail, n));

            let source = match bound {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            };

            targets.push(Target { owner: owner.into(), path, site, source });
        }

        Ok(Ok(Experiment {
            scenario,
            targets,
            name: root.name().unwrap().text().into(),
            nanos: spec.nanos,
        }))
    }
}

pub(super) fn lower(p: &DynamicPlan, paths: &[String], expt: Experiment) -> Result<SeriesIr, Issue> {
    let period = expt
        .nanos
        .checked_mul(p.hz as u128)
        .filter(|v| v.is_multiple_of(1_000_000_000))
        .map(|v| v / 1_000_000_000)
        .filter(|v| *v <= i64::MAX as u128)
        .ok_or_else(|| Issue::new(expt.targets[0].site, E::Domain))? as u64;

    let mut requests = vec![];

    for t in expt.targets {
        let missing = || Issue::new(t.site, E::Missing);
        let owner = p.actors.iter().position(|name| name == &t.owner).ok_or_else(missing)? as u32;
        let family = p.families.as_ref().is_some_and(|f| f.domains.contains_key(&owner));

        let source = match t.source {
            Projection::Balance(field) => {
                let key = format!("{}.{}", t.owner, field);
                let slot = paths.iter().position(|s| *s == key).ok_or_else(missing)? as u32;
                let range = p.families.as_ref().map_or(slot..slot + 1, |f| f.accounts.range(slot));

                if family {
                    Source::Members { first: range.start, count: range.end - range.start }
                } else {
                    Source::Balance(range.start)
                }
            }
            Projection::State(field) => {
                let template = p
                    .state
                    .iter()
                    .position(|s| s.owner == owner && s.name == field)
                    .ok_or_else(missing)? as u32;

                if family {
                    Source::StateMembers { template }
                } else {
                    Source::State(p.families.as_ref().map_or(template, |f| f.states.range(template).start))
                }
            }
        };

        requests.push(Request {
            name: t.path,
            source,
            expected: None,
            audience: Audience::Owner,
        });
    }

    Ok(SeriesIr { arm: expt.name, period, requests })
}
