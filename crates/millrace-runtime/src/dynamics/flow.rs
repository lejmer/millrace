mod integration;

use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_stochastic::{CustomLaw, HistoryPoint, Increment, Path, Stream, Trial};
use millrace_symbols::dynamics::{Delivery, Dynamics, Guard, Method, Payload, Time};
use serde::{Deserialize, Serialize};

use super::{Outcome, Progress, Record, Run};

#[derive(Serialize, Deserialize)]
pub(super) struct Flow {
    pub value: f64,
    pub armed: bool,
    crossings: u64,
    anchor: HistoryPoint,
    rate: f64,
    guard: Option<Guard>,
    history: Vec<HistoryPoint>,
    retain: bool,
}

impl Flow {
    fn anchored_value(&self, tick: u64, hz: u32, start: u64) -> f64 {
        self.anchor.value + self.rate * (tick.saturating_sub(self.anchor.tick.max(start)) as f64 / f64::from(hz))
    }

    fn hit(&self, next: f64) -> bool {
        self.armed && self.guard.is_some_and(|g| g.active(next))
    }

    fn observe(&mut self, point: HistoryPoint) {
        if let Some(g) = self.guard {
            if g.active(point.value) {
                self.armed = false;
            } else if g.rearm {
                self.armed = true;
            }
        }

        self.value = point.value;

        if self.retain {
            self.history.push(point)
        }
    }

    pub fn reset(&mut self, tick: u64, x: f64, rate: bool) {
        if rate {
            self.rate = x;
        } else {
            self.observe(HistoryPoint { tick, value: x });
        }

        self.anchor = HistoryPoint { tick, value: self.value };
    }
}

pub(super) struct Solver<'a> {
    realisation: millrace_symbols::dynamics::Realisation,
    laws: Vec<Option<&'a dyn CustomLaw>>,
    paths: Vec<Option<Path>>,
    before: Vec<integration::Before>,
    trial: Vec<f64>,
    predicted: Vec<f64>,
    hits: Vec<usize>,
    renewals: Vec<(usize, f64)>,
}

impl<'a> Solver<'a> {
    pub(super) fn providers(&self) -> impl Iterator<Item = (usize, [u8; 32])> + '_ {
        self.laws
            .iter()
            .enumerate()
            .filter_map(|(i, law)| Some((i, law.as_ref()?.configuration())))
    }

    pub fn new(
        plan: &DynamicPlan,
        laws: &[&'a dyn CustomLaw],
        realisation: millrace_symbols::dynamics::Realisation,
    ) -> Result<Self, Failure> {
        let n = plan.processes.len();
        let mut selected = Vec::with_capacity(n);

        for p in &plan.processes {
            if let Dynamics::Custom { law, version } = p.dynamics {
                let mut candidates = laws.iter().copied().filter(|l| {
                    let c = l.interpretation();

                    (c.law, c.version, c.method, c.integral) == (law, version, p.method, p.integral)
                });

                let chosen = candidates.next().ok_or(Fault::Incompatible)?;

                if candidates.next().is_some() || !chosen.interpretation().refinable {
                    return Err(Fault::Incompatible.into());
                }

                selected.push(Some(chosen));
            } else {
                selected.push(None);
            }
        }

        let paths = plan
            .processes
            .iter()
            .map(|p| {
                p.driver
                    .map(|i| {
                        Path::new(
                            &plan.drivers[i as usize],
                            realisation,
                            p.clock.map_or(plan.hz, |c| c.ticks_per_unit),
                        )
                    })
                    .transpose()
                    .map_err(|_| Fault::Incompatible)
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            realisation,
            paths,
            laws: selected,
            before: Vec::with_capacity(n),
            trial: vec![0.0; n],
            predicted: vec![0.0; n],
            hits: Vec::new(),
            renewals: Vec::new(),
        })
    }

    pub fn initial(&self, plan: &DynamicPlan) -> Result<Vec<Flow>, Fault> {
        plan.processes
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut guard = p.guard;

                let rate = match p.dynamics {
                    Dynamics::Affine { intercept, .. } => intercept,
                    Dynamics::Hazard { intensity, threshold } => {
                        let value = threshold.unwrap_or_else(|| {
                            let d = &plan.drivers[p.driver.unwrap() as usize];

                            Stream::new(d, self.realisation).exponential(0)
                        });

                        if !(value.is_finite() && value > 0.0) {
                            return Err(Fault::Numerical);
                        }

                        guard.as_mut().unwrap().level = value;

                        intensity
                    }
                    _ => 0.0,
                };

                let anchor = HistoryPoint { tick: plan.start, value: p.initial };
                let retain = self.laws[i].is_some_and(|l| l.interpretation().history);

                let history = if retain {
                    vec![anchor]
                } else {
                    vec![]
                };

                Ok(Flow {
                    crossings: 0,
                    value: p.initial,
                    armed: guard.is_some_and(|g| !g.active(p.initial) || g.initially_active),
                    anchor,
                    guard,
                    rate,
                    history,
                    retain,
                })
            })
            .collect()
    }

    /// The predictor and corrector each read one common vector across coupled coordinates.
    fn trial(
        &mut self,
        plan: &DynamicPlan,
        flows: &[Flow],
        members: &[usize],
        from: u64,
        to: u64,
    ) -> Result<(bool, f64), Fault> {
        let h = (to - from) as f64 / f64::from(plan.hz);
        let mut accepted = true;
        let mut maximum = 0.0f64;

        for &i in members {
            let p = &plan.processes[i];
            let flow = &flows[i];
            let x = flow.value;

            if from < plan.evolution_start(i) {
                self.predicted[i] = x;
                continue;
            }

            // Clock coordinates are absolute. Refining a trial splits
            // the same driver interval and never rounds a new duration.
            let (from, to, h) = if let Some(clock) = p.clock {
                let source = clock.process as usize;
                let start = flows[source].value;
                let end = self.predicted[source];

                if end < start {
                    return Err(Fault::InvalidTime);
                }

                let a = clock.coordinate(start).ok_or(Fault::InvalidTime)?;
                let b = clock.coordinate(end).ok_or(Fault::InvalidTime)?;

                if a == b {
                    self.predicted[i] = x;
                    continue;
                }

                (a, b, (b - a) as f64 / f64::from(clock.ticks_per_unit))
            } else {
                (from, to, h)
            };

            let driver = p.driver.map(|d| &plan.drivers[d as usize]);
            let path = self.paths[i];

            let increment = |kind| {
                path.ok_or(Fault::Missing)?
                    .increment(kind, from, to)
                    .map_err(|_| Fault::Numerical)
            };

            let (y, error) = match p.dynamics {
                Dynamics::Affine { .. } if p.method == Method::Linear => {
                    (flow.anchored_value(to, plan.hz, plan.evolution_start(i)), 0.0)
                }
                Dynamics::Hazard { .. } => (flow.anchored_value(to, plan.hz, plan.evolution_start(i)), 0.0),
                Dynamics::Affine { intercept, slope } => {
                    let rhs = p
                        .links
                        .iter()
                        .fold(intercept + slope * x, |sum, &(j, w)| sum + w * flows[j as usize].value);

                    (x + h * rhs, 0.0)
                }
                Dynamics::Diffusion { drift, volatility, geometric } => {
                    let noise = volatility * increment(Increment::Brownian)?;
                    let change = drift * h + noise;

                    let first = if geometric {
                        x * change
                    } else {
                        change
                    };

                    let next = if geometric && p.method == Method::StochasticHeun {
                        x + 0.5 * (first + (x + first) * change)
                    } else {
                        x + first
                    };

                    // This family has an analytic coupled control. It does not
                    // require a new random variable, even on a one-tick trial.
                    let error = if geometric {
                        let correction = if p.method == Method::EulerMaruyama {
                            0.5 * volatility * volatility * h
                        } else {
                            0.0
                        };

                        (next - x * (change - correction).exp()).abs()
                    } else {
                        0.0
                    };

                    (next, error)
                }
                Dynamics::Levy {
                    drift,
                    volatility,
                    cutoff: _,
                    small_variance,
                    gaussian_tail,
                } => {
                    let path = path.ok_or(Fault::Missing)?;
                    let mut y = x + drift * h;

                    if volatility != 0.0 {
                        y += volatility * increment(Increment::Brownian)?;
                    }

                    if gaussian_tail && small_variance > 0.0 {
                        y += small_variance.sqrt()
                            * path
                                .component(u64::MAX)
                                .increment(Increment::Brownian, from, to)
                                .map_err(|_| Fault::Numerical)?;
                    }

                    for bin in &p.jumps {
                        let count = path
                            .component(bin.key)
                            .increment(Increment::Count { intensity: bin.intensity }, from, to)
                            .map_err(|_| Fault::Numerical)?;

                        let compensator = if bin.size.abs() <= 1.0 {
                            bin.intensity * h
                        } else {
                            0.0
                        };

                        y += bin.size * (count - compensator);
                    }

                    (y, 0.0)
                }
                Dynamics::CompoundPoisson { intensity, jump, drift } => {
                    (x + drift * h + jump * increment(Increment::Count { intensity })?, 0.0)
                }
                Dynamics::Gamma { activity, scale } => (x + increment(Increment::Gamma { activity, scale })?, 0.0),
                Dynamics::Custom { .. } => self.laws[i]
                    .unwrap()
                    .trial(Trial {
                        from,
                        to,
                        hz: plan.hz,
                        value: x,
                        history: &flow.history,
                        path,
                        stream: driver.map(|d| Stream::new(d, self.realisation)),
                        tolerance: p.tolerance,
                    })
                    .map_err(|_| Fault::Numerical)?,
            };

            if !y.is_finite() || !error.is_finite() || error < 0.0 {
                return Err(Fault::Numerical);
            }

            accepted &= error <= p.tolerance;
            maximum = maximum.max(error);
            self.predicted[i] = y;
        }

        for &i in members {
            let p = &plan.processes[i];
            let flow = &flows[i];
            let mut y = self.predicted[i];

            if from < plan.evolution_start(i) {
                self.trial[i] = flow.value;
                continue;
            }

            if let Dynamics::Affine { intercept, slope } = p.dynamics
                && p.method == Method::AdaptiveHeun
            {
                let rhs = p
                    .links
                    .iter()
                    .fold(intercept + slope * y, |sum, &(j, w)| sum + w * self.predicted[j as usize]);

                let corrected = 0.5 * (flow.value + y + h * rhs);
                let error = (corrected - y).abs();

                if !corrected.is_finite() {
                    return Err(Fault::Numerical);
                }

                maximum = maximum.max(error);
                accepted &= error <= p.tolerance;
                y = corrected;
            }

            self.trial[i] = y;

            if flow.hit(y) {
                self.hits.push(i)
            }
        }

        Ok((accepted, maximum))
    }
}

impl Run<'_> {
    pub(super) fn initial_guards(&mut self) -> Result<(), Failure> {
        for (i, flow) in self.data.flows.iter().enumerate() {
            if flow.hit(flow.value) {
                self.solver.hits.push(i)
            }
        }

        self.check_hits()?;
        self.publish_hits();

        Ok(())
    }

    fn check_hits(&self) -> Result<(), Fault> {
        self.data
            .next
            .checked_add(self.solver.hits.len() as u64)
            .ok_or(Fault::Exhausted)?;

        for &i in &self.solver.hits {
            self.data.flows[i].crossings.checked_add(1).ok_or(Fault::Exhausted)?;
        }

        Ok(())
    }

    pub(super) fn capture_crossings(&self, out: &mut super::Commit) {
        let first = self.data.next - self.solver.hits.len() as u64;

        for (index, &i) in self.solver.hits.iter().enumerate() {
            let g = self.data.flows[i].guard.unwrap();

            out.records.push(Record {
                at: Time::new(self.data.tick, g.batch),
                sequence: self.data.sequence,
                route: g.route,
                delivery: first + index as u64,
                outcome: Outcome::Crossing(i as u32),
            });
        }
    }

    fn publish_hits(&mut self) {
        for &i in &self.solver.hits {
            let flow = &mut self.data.flows[i];

            flow.armed = false;

            let g = flow.guard.unwrap();
            let id = self.data.next;
            let at = Time::new(self.data.tick, g.batch);

            self.data.next += 1;

            let occurrence = super::occurrence(2, &[self.plan.processes[i].key, flow.crossings]);

            flow.crossings += 1;

            self.queue.insert(Delivery {
                id,
                occurrence,
                revision: 0,
                route: g.route,
                occurred: at.tick,
                at,
                precedence: None,
                fields: Payload::new(),
            });

            if self.plan.trace {
                self.data.trace.push(Record {
                    at,
                    sequence: self.data.sequence,
                    route: g.route,
                    delivery: id,
                    outcome: Outcome::Crossing(i as u32),
                });
            }
        }
    }

    pub(super) fn advance_prefix(
        &mut self,
        end: u64,
        accept: impl FnOnce(Progress) -> Result<(), Fault>,
    ) -> Result<Progress, Fault> {
        self.solver.remember(&self.data.flows);

        let result = self.propose_prefix(end, accept);

        if result.is_err() {
            self.solver.rollback(&mut self.data.flows);
        }

        result
    }

    fn propose_prefix(
        &mut self,
        end: u64,
        accept: impl FnOnce(Progress) -> Result<(), Fault>,
    ) -> Result<Progress, Fault> {
        let mut evidence = self.data.evidence;

        let target = self
            .solver
            .integrate(self.plan, &mut self.data.flows, self.data.tick, end, &mut evidence)?;

        self.check_hits()?;

        // A renewing hazard keeps overshoot. Two arrivals within a single
        // tick cannot be ordered under this clock and must fail before commit.
        self.solver.renewals.clear();

        for &i in &self.solver.hits {
            let p = &self.plan.processes[i];

            if let Dynamics::Hazard { threshold, .. } = p.dynamics
                && let Some(g) = self.data.flows[i].guard
                && g.rearm
            {
                let spacing = threshold.unwrap_or_else(|| {
                    Stream::new(&self.plan.drivers[p.driver.unwrap() as usize], self.data.realisation)
                        .exponential(self.data.flows[i].crossings + 1)
                });

                let next = g.level + spacing;

                if !next.is_finite() || next <= self.solver.trial[i] {
                    return Err(Fault::Ordering);
                }

                self.solver.renewals.push((i, next));
            }
        }

        let progress = Progress::Prefix(target);
        let sequence = self.data.sequence.checked_add(1).ok_or(Fault::Exhausted)?;

        accept(progress)?;

        self.data.tick = target;
        self.data.expirations.advance(self.plan, &mut self.data.history, self.data.tick);
        self.data.same_time = 0;
        self.data.sequence = sequence;
        self.data.evidence = evidence;

        self.publish_hits();

        for &(i, level) in &self.solver.renewals {
            let flow = &mut self.data.flows[i];

            flow.guard.as_mut().unwrap().level = level;
            flow.armed = true;
        }

        Ok(progress)
    }
}

impl Solver<'_> {
    pub fn validate_restored(&self, plan: &DynamicPlan, flows: &[Flow], tick: u64) -> Result<(), Fault> {
        let initial = self.initial(plan)?;

        for ((f, mut original), p) in flows.iter().zip(initial).zip(&plan.processes) {
            if matches!(p.dynamics, Dynamics::Hazard { .. })
                && let Some(g) = &mut original.guard
                && g.rearm
            {
                let level = f.guard.ok_or(Fault::Checkpoint)?.level;

                if !level.is_finite() || level < g.level || level <= f.value {
                    return Err(Fault::Checkpoint);
                }

                g.level = level;
            }

            if !f.value.is_finite()
                || !f.rate.is_finite()
                || !f.anchor.value.is_finite()
                || f.anchor.tick > tick
                || f.retain != original.retain
                || f.guard != original.guard
                || !f.history.is_sorted_by_key(|p| p.tick)
                || f.history.iter().any(|p| p.tick > tick || !p.value.is_finite())
            {
                return Err(Fault::Checkpoint);
            }
        }

        Ok(())
    }
}
