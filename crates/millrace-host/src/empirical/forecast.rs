use super::{E, Fact, Issue, Limits, Time, Training};
use millrace::{
    Data,
    estimation::Error,
    forecast::{Horizon, Plan, Refit, Report},
};
use millrace_base::Cancellation;
use millrace_frontend::Workspace;
use millrace_model_ir::data::Partition;
use millrace_numerics::Number;
use millrace_symbols::Type;

fn tick(value: &Data, grid: millrace_symbols::time::Grid) -> Option<u64> {
    let Data::Num(Number::Ratio(q)) = value else {
        return None;
    };

    grid.ticks(*q)
}

impl Training<'_> {
    pub fn forecast(
        &self,
        workspace: &Workspace,
        module: &str,
        schedule: &str,
        column: &str,
        outcomes: &Partition,
        stop: &dyn Cancellation,
    ) -> Result<Report, Issue> {
        let invalid = |kind| Issue::new(outcomes.site, kind).with_related(self.partition.site);

        if outcomes.sample != self.partition.sample || outcomes.source != self.partition.source {
            return Err(invalid(E::TypeMismatch));
        }

        self.check_libraries(workspace, &["std.forecast", "std.time"], stop)?;

        let value = workspace.evaluate_with_evidence(module, schedule)?;

        let (Type::Nominal(name, args), Data::Record(fields)) = (&value.ty, &value.value) else {
            return Err(invalid(E::TypeMismatch));
        };

        use millrace_symbols::known::names;

        if !args.is_empty() {
            return Err(invalid(E::TypeMismatch));
        }

        let grid = outcomes.source.frequency.grid();
        let exact = |v: &Data| tick(v, grid).ok_or_else(|| invalid(E::Domain));

        let (fields, refit) = match (name.as_ref(), fields.as_ref()) {
            (names::FORECAST, fields) => (fields, None),
            (names::WALK_FORWARD, [Data::Record(inner), width, gap]) => {
                let width = match width {
                    Data::Absent => None,
                    value => Some(exact(value)?),
                };

                (inner.as_ref(), Some(Refit { width, gap: exact(gap)? }))
            }
            _ => return Err(invalid(E::TypeMismatch)),
        };

        let [Data::List(entries), cutoff] = fields else {
            return Err(invalid(E::TypeMismatch));
        };

        let limit = Limits::default().rows;
        let mut schedule = Vec::new();

        if entries.len() > limit {
            return Err(invalid(E::ResourceLimit));
        }

        schedule
            .try_reserve_exact(entries.len())
            .map_err(|_| invalid(E::ResourceLimit))?;

        for row in entries.iter() {
            if stop.cancelled() {
                return Err(invalid(E::ResourceLimit));
            }

            let Data::Record(fields) = row else {
                return Err(invalid(E::TypeMismatch));
            };

            let [anchor, decision, target] = fields.as_ref() else {
                return Err(invalid(E::TypeMismatch));
            };

            schedule.push(Horizon {
                anchor: exact(anchor)?,
                decision: Time::new(exact(decision)?, 0),
                target: exact(target)?,
            });
        }

        let plan = Plan {
            training: self.sample.clone(),
            purpose: outcomes.purpose,
            outcomes: outcomes.start..outcomes.end,
            scored_at: Time::new(exact(cutoff)?, 0),
            schedule,
        };

        let access = |_, f: Fact| Some(f.available);
        let id = self.column(column)?.0;

        match refit {
            Some(policy) => plan.walk_forward(&self.snapshot, &access, id, policy, limit, stop),
            None => plan.run(&self.snapshot, &access, id, limit, stop),
        }
        .map_err(|e| {
            invalid(match e {
                Error::Limit | Error::Cancelled => E::ResourceLimit,
                Error::NonNumeric(_) => E::TypeMismatch,
                Error::Protected => E::Contract,
                _ => E::Domain,
            })
        })
    }
}
