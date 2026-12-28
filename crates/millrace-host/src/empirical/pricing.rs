//! Bind the written std.pricing terms to a synchronized, authorized
//! surface. The pricing kernels never see source modules or provider paths.
use super::{E, Fact, Issue, Limits, Time, Training};
use millrace::{
    Data,
    calibration::{
        Columns, Curve, Event, Market, Rejection,
        authored::{Comparison, Model},
    },
};
use millrace_base::Cancellation;
use millrace_frontend::Workspace;
use millrace_numerics::{Number, statistics::Failure};
use millrace_symbols::Type;
use millrace_symbols::known::names;
use std::sync::Arc;

pub struct Valuation {
    site: millrace_source::SourceSpan,
    pub snapshot: [u8; 32],
    pub policy: [u8; 32],
    pub cutoff: Time,
    pub price: Type,
    pub market: Market,
    pub curve: Option<Arc<Curve>>,
    pub withheld: Vec<u64>,
    pub comparison: Comparison,
}

fn number(value: &Data) -> Option<f64> {
    let Data::Num(n) = value else {
        return None;
    };

    if let Number::Real(x) = n {
        return Some(*x);
    }

    let Number::Real(x) = n.to_real().ok()? else {
        return None;
    };

    Some(x)
}

impl Training<'_> {
    pub fn calibrate(
        &self,
        workspace: &Workspace,
        module: &str,
        terms: &str,
        stop: &dyn Cancellation,
    ) -> Result<Valuation, Issue> {
        self.calibrate_market(workspace, module, terms, None, stop)
    }

    pub fn calibrate_market(
        &self,
        workspace: &Workspace,
        module: &str,
        terms: &str,
        rates: Option<&Training<'_>>,
        stop: &dyn Cancellation,
    ) -> Result<Valuation, Issue> {
        let issue = |kind| Issue::new(self.partition.site, kind);
        let invalid = || issue(E::TypeMismatch);

        self.check_libraries(workspace, &["std.pricing", "std.finance", "std.time"], stop)?;

        let site = self.partition.site;
        let plan = workspace.selected_procedure(module, terms, site, stop)?;
        let entry = plan.roots[0].1;

        let mut machine = millrace_vm::procedure::Machine::prepare(&plan, Default::default())
            .ok_or_else(|| issue(E::ResourceLimit))?;

        let value = machine
            .evaluate(entry, &[])
            .map_err(|e| millrace_frontend::procedure_failure(e, site))?;

        if machine.evidence.iter().any(|(_, s)| s.warning) {
            return Err(issue(E::Solver));
        }

        let (Type::Nominal(name, args), Data::Record(fields)) = (&plan.routines[entry].result, &value) else {
            return Err(invalid());
        };

        let source = &self.partition.source;

        if name.as_ref() != millrace_symbols::known::names::TERMS
            || source.schema.qualified() != millrace_symbols::known::names::CHAIN
            || args.as_ref() != source.arguments.as_slice()
            || args.len() != 2
        {
            return Err(invalid());
        }

        let [
            spot,
            rate,
            dividend,
            delay,
            probability,
            Data::List(keys),
            Data::List(laws),
            Data::Callable(residual),
        ] = fields.as_ref()
        else {
            return Err(invalid());
        };

        if !matches!(spot,Data::Num(Number::Ratio(q)) if q.numerator()>0 && q.numerator()<=1i64<<53 && q.denominator()==1)
        {
            return Err(issue(E::Domain));
        }

        let market = Market {
            spot: number(spot).ok_or_else(invalid)?,
            rate: number(rate).ok_or_else(invalid)?,
            yield_rate: number(dividend).ok_or_else(invalid)?,
        };

        let event = Event {
            years: number(delay).ok_or_else(invalid)? / (365. * 86400.),
            probability: number(probability).ok_or_else(invalid)?,
        };

        let mut withheld = keys
            .iter()
            .map(|key| match key {
                Data::Num(Number::Int(v)) => u64::try_from(*v).map_err(|_| issue(E::Domain)),
                _ => Err(invalid()),
            })
            .collect::<Result<Vec<_>, _>>()?;

        withheld.sort_unstable();

        let columns = Columns {
            strike: "strike",
            call: "call",
            expiry: "expiry",
            bid: "bid",
            ask: "ask",
        };

        let curve = if let Some(strip) = rates {
            let at = strip.partition.site;
            let source = &strip.partition.source;

            if source.schema.qualified() != names::FORWARD_STRIP || source.arguments.as_slice() != &args[..1] {
                return Err(Issue::new(at, E::TypeMismatch));
            }

            let fields = [
                strip.column("start_tick")?.0,
                strip.column("end_tick")?.0,
                strip.column("basis_points")?.0,
            ];

            let curve = Curve::prepare(
                &strip.snapshot,
                &|_, f: Fact| Some(f.available),
                strip.sample.clone(),
                fields,
                Limits::default().rows,
                stop,
            )
            .map_err(|e| {
                Issue::new(
                    at,
                    match e {
                        millrace::estimation::Error::Cancelled | millrace::estimation::Error::Limit => E::ResourceLimit,
                        _ => E::Domain,
                    },
                )
            })?;

            Some(Arc::new(curve))
        } else {
            None
        };

        let unsupported = |error| match error {
            millrace::Problem::Unsupported(Some(at)) => Issue::new(at, E::InvalidCall),
            millrace::Problem::Contract(at) => Issue::new(at, E::Contract),
            millrace::Problem::Domain(at) => Issue::new(at, E::Domain),
            millrace::Problem::Nondifferentiable(at) => Issue::new(at, E::Solver),
            millrace::Problem::Limit => issue(E::ResourceLimit),
            _ => invalid(),
        };

        let objective = millrace::specialize(&plan, *residual).map_err(unsupported)?;
        let objective_name = &plan.routines[*residual].name;

        if laws.is_empty() || laws.len() > 64 {
            return Err(issue(E::ResourceLimit));
        }

        let mut models = Vec::with_capacity(laws.len());

        for law in laws.iter() {
            use millrace_numerics::statistics::nonlinear::{Bounds, dynamic::Search};

            let Data::Record(fields) = law else {
                return Err(invalid());
            };

            let [
                Data::List(ranges),
                Data::List(points),
                tol,
                Data::Num(Number::Int(limit)),
                Data::Callable(exact),
                Data::Callable(path),
                Data::Callable(density),
                Data::Callable(discount),
            ] = fields.as_ref()
            else {
                return Err(invalid());
            };

            if !(1..=16).contains(&ranges.len()) || !(1..=128).contains(&points.len()) || !(1..=100000).contains(limit)
            {
                return Err(issue(E::ResourceLimit));
            }

            let bounds = ranges
                .iter()
                .map(|v| {
                    let Data::Record(b) = v else {
                        return Err(invalid());
                    };

                    let [lo, hi] = b.as_ref() else {
                        return Err(invalid());
                    };

                    Ok(Bounds {
                        lower: number(lo).ok_or_else(invalid)?,
                        upper: number(hi).ok_or_else(invalid)?,
                    })
                })
                .collect::<Result<Vec<_>, Issue>>()?;

            let starts = points
                .iter()
                .map(|v| {
                    let Data::List(p) = v else {
                        return Err(invalid());
                    };

                    if p.len() != bounds.len() {
                        return Err(invalid());
                    }

                    p.iter()
                        .zip(&bounds)
                        .map(|(x, b)| {
                            number(x)
                                .filter(|v| (b.lower..=b.upper).contains(v))
                                .ok_or_else(|| issue(E::Domain))
                        })
                        .collect::<Result<Vec<_>, Issue>>()
                })
                .collect::<Result<Vec<_>, Issue>>()?;

            let prepare = |id| {
                millrace::specialize_record(&plan, id, ranges.len(), names::PRICING_INPUTS, 9).map_err(unsupported)
            };

            models.push(Model {
                name: plan.routines[*exact].name.to_string(),
                path_name: plan.routines[*path].name.to_string(),
                search: Search {
                    bounds,
                    starts,
                    tolerance: number(tol).ok_or_else(invalid)?,
                    evaluations: *limit as usize,
                },
                expectation: prepare(*exact)?,
                realization: prepare(*path)?,
                density_name: plan.routines[*density].name.to_string(),
                discount_name: plan.routines[*discount].name.to_string(),
                density: prepare(*density)?,
                discount: prepare(*discount)?,
            });
        }

        let surface = self.market_surface(market, columns, curve.clone(), stop)?;
        let identity = surface.identity();
        let price = identity.price.clone();
        let snapshot = identity.fingerprint;

        let comparison = surface
            .compare_authored(&withheld, event, models, (objective_name, &objective), stop)
            .map_err(|e| {
                issue(match e {
                    Rejection::Kernel(problem) => return unsupported(problem),
                    Rejection::Score(Failure::Cancelled) => E::ResourceLimit,
                    Rejection::Solver(e) if e.failure == Failure::Cancelled => E::ResourceLimit,
                    Rejection::Incompatible | Rejection::Protected => E::Domain,
                    _ => E::Solver,
                })
            })?;

        Ok(Valuation {
            site: self.partition.site,
            snapshot,
            policy: self.sample.policy,
            cutoff: self.sample.known_at,
            price,
            market,
            curve,
            withheld,
            comparison,
        })
    }
}

mod paths;

pub use paths::{Paths, Simulation};

impl Valuation {
    pub fn rate_model(&self, workspace: &Workspace, module: &str, name: &str) -> Result<f64, Issue> {
        let term = workspace.evaluate_with_evidence(module, name)?;
        let invalid = || Issue::new(self.site, E::TypeMismatch);

        let (Type::Nominal(id, _), Data::Record(fields)) = (&term.ty, &term.value) else {
            return Err(invalid());
        };

        let [volatility] = fields.as_ref() else {
            return Err(invalid());
        };

        if id.as_ref() != names::HO_LEE {
            return Err(invalid());
        }

        number(volatility).filter(|v| *v >= 0.).ok_or_else(invalid)
    }
}
