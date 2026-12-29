//! Source deployments construct the same typed selection as an imported job.
//! Neither the engine nor the comparison runner needs access to syntax.
mod calendar;
mod services;

use super::{
    E, Index, Issue, Job, Map, Selection, SourceSpan, Workspace,
    selection::{Authority, Issuance},
    services::{Metrics, Services},
};
use crate::comparison::Policy;
use calendar::Calendar;
use millrace_binder::deployment::{self, Call, Form, Value};
use millrace_model_ir::dynamics::Retention;
use millrace_symbols::Basis;
use millrace_syntax::{Kind as K, SyntaxNode as Node};
use std::collections::BTreeSet;

type Checked<T> = Result<T, Issue>;

pub struct Deployment {
    pub module: String,
    pub job: Job,
    pub through: u64,
    first: chrono::NaiveDate,
    pub policy: Option<Policy>,
    pub site: SourceSpan,
}

impl Deployment {
    /// Inclusive end of a whole number of months from January 1 on this
    /// deployment's UTC calendar. The compiled schedule covers one year.
    pub fn through_months(&self, months: u32) -> Option<u64> {
        if !(1..=12).contains(&months) {
            return None;
        }

        let end = self.first.checked_add_months(chrono::Months::new(months))?;
        let days = (end - self.first).num_days() as u64;

        Some(days * 86_400 * u64::from(self.job.scenario.ticks_per_second) - 1)
    }
}

fn error(n: Node<'_>, kind: E) -> Issue {
    Issue::source(n.significant_span(), kind, n.trimmed())
}

fn selected<'a>(index: &'a Index, module: &str, name: &str, site: SourceSpan) -> Checked<Node<'a>> {
    index
        .resolve(module, name)
        .and_then(|id| index.node(&id))
        .ok_or_else(|| Issue::new(site, E::Unknown))
}

impl Workspace {
    /// An unnamed run requires a unique baseline in the entry module.
    pub fn deployment(&self, module: &str, name: Option<&str>, site: SourceSpan) -> Checked<Option<Deployment>> {
        let index = self.index(&|| false).unwrap();

        let root = if let Some(name) = name {
            selected(&index, module, name, site)?
        } else {
            let tree = index.tree(module).ok_or_else(|| Issue::new(site, E::Unknown))?;

            let mut candidates = tree
                .roots()
                .filter_map(|r| r.child(K::Experiment))
                .filter(|&n| deployment::form(n) == Some(Form::Run));

            let Some(first) = candidates.next() else {
                return Ok(None);
            };

            if let Some(second) = candidates.next() {
                return Err(error(second, E::Ambiguous).with_related(first.significant_span()));
            }

            first
        };

        bind(self, &index, root).map(Some)
    }

    pub(crate) fn check_deployment(&self, index: &Index, root: Node<'_>) -> Checked<()> {
        let mut run = bind(self, index, root)?;

        if let Some(policy) = run.policy {
            run.job = policy.apply_to_job(run.job, run.site)?;
        }

        self.simulation(&run.module, run.job, run.site).map(|_| ())
    }
}

fn bind(workspace: &Workspace, index: &Index, root: Node<'_>) -> Checked<Deployment> {
    let module = index
        .module_for(root.span().source().file)
        .ok_or_else(|| error(root, E::Unknown))?;

    let (baseline, treatment) = if deployment::form(root) == Some(Form::Policy) {
        let policy = deployment::bind(root, Form::Policy)?;
        let name = deployment::reference(policy.reference);

        (
            selected(index, module, &name, policy.reference.significant_span())?,
            Some(policy),
        )
    } else {
        (root, None)
    };

    let mut definition = deployment::bind(baseline, Form::Run)?;

    let module = index
        .module_for(baseline.span().source().file)
        .ok_or_else(|| error(baseline, E::Unknown))?;

    let site = root.name().ok_or_else(|| error(root, E::Missing))?.span();
    let arm = baseline.name().ok_or_else(|| error(baseline, E::Missing))?.text().to_owned();

    let header = definition
        .bindings
        .remove("calendar")
        .ok_or_else(|| error(baseline, E::Missing))?;

    let mut job = Job::default();
    let mut scope = Scope::new(workspace, index, module, header, &definition, &mut job.scenario)?;

    job.economy = Some(scope.selection(definition, arm)?);

    let policy = treatment
        .map(|policy| {
            let mut changes = Map::new();

            for (target, value) in policy.substitutions {
                if target.split('.').count() < 3 {
                    return Err(error(value, E::InvalidCall));
                }

                let replacement = deployment::reference(value);

                changes.insert(format!("/economy/substitutions/{target}"), replacement.into());
            }

            for (path, v) in policy.bindings {
                let (pointer, scale) = scope.paths.get(&path).ok_or_else(|| error(v.0, E::Unknown))?;

                changes.insert(pointer.clone(), v.number(*scale)?.into());
            }

            Ok::<_, Issue>(Policy {
                arm: root.name().ok_or_else(|| error(root, E::Missing))?.text().into(),
                changes,
            })
        })
        .transpose()?;

    Ok(Deployment {
        module: module.to_owned(),
        job,
        through: scope.calendar.end - 1,
        first: scope.calendar.first,
        policy,
        site,
    })
}

struct Scope<'a> {
    index: &'a Index,
    module: &'a str,
    currency: Basis,
    calendar: Calendar,
    period: u64,
    paths: Map<String, (String, u8)>,
}

impl<'a> Scope<'a> {
    fn new<'v>(
        workspace: &Workspace,
        index: &'a Index,
        module: &'a str,
        value: Value<'v>,
        definition: &deployment::Definition<'v>,
        s: &mut super::ScenarioIr,
    ) -> Checked<Self> {
        let mut header = value.call()?;

        if header.name != "Calendar" {
            return Err(error(header.site, E::TypeMismatch));
        }

        let calendar = Calendar::new(workspace, index, module, &mut header, definition)?;
        let currency = header.take("currency")?;
        let currency = deployment::unit(index, module, &currency.path()?, currency.0, "std.finance.Currency")?;
        let period = calendar.duration(header.take("period")?)?;

        if period == 0 || !calendar.end.is_multiple_of(period) {
            return Err(error(header.site, E::Domain));
        }

        s.revision = 1;
        s.batch_limit = 32;
        s.work_limit = 50_000_000;
        s.retention = Retention::Required { archive: vec![], trace: false };
        s.ticks_per_second = calendar.hz;
        s.realisation.seed = header.optional("seed").map(Value::integer).transpose()?.unwrap_or(0);
        header.finish()?;

        Ok(Self {
            index,
            module,
            currency,
            calendar,
            period,
            paths: Map::new(),
        })
    }

    fn selection(&mut self, definition: deployment::Definition<'_>, arm: String) -> Checked<Selection> {
        let mut selection = Selection {
            scenario: deployment::reference(definition.reference),
            clocks: Default::default(),
            parameters: Map::new(),
            substitutions: Map::new(),
            rosters: Map::new(),
            deliveries: vec![],
            services: None,
            metrics: None,
            provider: None,
        };

        selection.clocks.max_error_ns = Some(1_000_000_000_u64.div_ceil(u64::from(self.calendar.hz)));

        let mut services = Services::default();
        let mut issues = vec![];
        let mut remaining = 1_000_000;
        let mut serials = BTreeSet::new();

        for (name, value) in definition.bindings {
            let mut call = value.call()?;

            match call.name {
                "Grant" => {
                    let serial = call.take("serial")?.integer()?;

                    if !serials.insert(serial) {
                        return Err(error(call.site, E::Duplicate));
                    }

                    let opening = call.optional("opening").map(|v| v.number(self.currency.scale)).transpose()?;
                    let max_opening = call.optional("maximum").map(|v| v.number(self.currency.scale)).transpose()?;

                    if opening.is_some() == max_opening.is_some() {
                        return Err(error(call.site, E::InvalidCall));
                    }

                    issues.push(Issuance {
                        resource: name,
                        serial,
                        unit: self.currency.identity.to_string(),
                        opening,
                        max_opening,
                        from: 0,
                        until: self.calendar.end,
                    });
                }
                "Monthly" | "TradingDays" => {
                    let ticks = self.calendar.dates(&mut call, &mut remaining)?;

                    selection.clocks.replay.insert(name, ticks);
                }
                _ => self.install(&mut services, name, &mut call)?,
            }

            call.finish()?;
        }

        if !issues.is_empty() {
            selection.provider = Some(Authority {
                name: "std.finance.Account".into(),
                version: 1,
                scope: 1,
                issues,
            });
        }

        selection.services = Some(services);

        if !definition.records.is_empty() {
            let mut requests = Map::new();

            for (name, v) in definition.records {
                requests.insert(name, services::metric(v)?);
            }

            selection.metrics = Some(Metrics { period: self.period, arm, requests });
        }

        Ok(selection)
    }
}
