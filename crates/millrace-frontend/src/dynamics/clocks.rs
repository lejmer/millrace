//! Resolve civil time and deployment pins once. Execution sees only grid ticks.
use super::*;
use millrace_model_ir::dynamics::{Date, HandlerIr, ProcessLaw, Resolution, RouteIr, TriggerIr};
use millrace_symbols::{
    clocks::{Adapter, Clock, Source},
    dynamics::Kind,
};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub civil: Map<String, Civil>,
    pub replay: Map<String, Vec<u64>>,
    pub adapters: Map<String, Adapter>,
    pub stop_before: Map<String, u64>,
    pub burst_limit: Option<u64>,
    pub scalar: bool,
    pub max_error_ns: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Civil {
    pub dates: Vec<Date>,
    pub resolution: Resolution,
}

pub(super) struct Mount<'a> {
    pub scenario: &'a mut ScenarioIr,
    pub actor: usize,
    pub role: &'a str,
    pub repetitions: &'a mut Map<String, usize>,
    pub activation: &'a ActivationIr,
    pub program: usize,
    pub kernels: &'a mut Vec<RoutineKernelPlan>,
    pub timers: &'a mut Vec<Clock>,
}

impl Settings {
    pub(super) fn finish(self) -> Result<(), Fault> {
        if self.stop_before.is_empty() && self.civil.is_empty() && self.adapters.is_empty() && self.replay.is_empty() {
            Ok(())
        } else {
            Err(Fault::Unresolved)
        }
    }

    pub(super) fn install(&mut self, m: Mount<'_>, h: &HandlerIr) -> Result<usize, Fault> {
        let s = m.scenario;
        let hz = s.ticks_per_second;

        if hz == 0 {
            return Err(Fault::InvalidTime);
        }

        let prefix = format!("{}.{}", s.actors[m.actor], m.role);
        let route = s.routes.len();

        let (mut name, source) = match &h.clock {
            None => {
                let minute = h.minute.ok_or(Fault::Calendar)?;
                let name = disambiguate(m.repetitions, format!("{prefix}.{:02}:{:02}", minute / 60, minute % 60));

                let source = if let Some(civil) = self.civil.remove(&name) {
                    let ticks = millrace_type_checker::dynamics::civil_ticks(
                        &civil.dates,
                        civil.resolution,
                        minute,
                        hz,
                        s.start,
                    )?;

                    Source::Listed(ticks)
                } else {
                    let day = hz.checked_mul(86_400).ok_or(Fault::InvalidTime)?;
                    let time = u64::from(minute) * 60 * hz;
                    let offset = s.start % day;

                    let delta = if time >= offset {
                        time - offset
                    } else {
                        day - (offset - time)
                    };

                    let first = s.start.checked_add(delta).ok_or(Fault::InvalidTime)?;

                    Source::Periodic { first, period: day }
                };

                (name, source)
            }
            Some(TriggerIr::Periodic { period, after }) => {
                let period = period.ticks(hz).ok_or(Fault::InvalidTime)?;
                let delay = after.ticks(hz).ok_or(Fault::InvalidTime)?;
                let first = s.start.checked_add(delay).ok_or(Fault::InvalidTime)?;

                (
                    format!("{prefix}.every_{period}_after_{delay}"),
                    Source::Periodic { first, period },
                )
            }
            Some(TriggerIr::Process { name, law, shared }) => {
                let name = format!("{prefix}.{name}");

                let source = match law {
                    ProcessLaw::Replay => Source::Listed(self.replay.remove(&name).ok_or(Fault::Missing)?),
                    ProcessLaw::Intensity { rate } | ProcessLaw::Renewal { rate } => {
                        if self
                            .max_error_ns
                            .is_some_and(|ns| u128::from(ns) * u128::from(hz) < 1_000_000_000)
                        {
                            return Err(Fault::InvalidTime);
                        }

                        let adapter = if matches!(law, ProcessLaw::Renewal { .. }) {
                            Some(self.adapters.remove(&name).ok_or(Fault::Unresolved)?)
                        } else {
                            None
                        };

                        let kernel = m.kernels.len();

                        let inputs =
                            millrace_dependency_analysis::coefficient::ports(&m.activation.computation.routines, *rate)
                                .ok_or(Fault::Kernel)?;

                        m.kernels.push(RoutineKernelPlan {
                            draws: millrace_compilation::procedure::model_draws(&m.activation.computation),
                            program: m.program,
                            before: None,
                            after: m.activation.computation.after,
                            outputs: vec![Kind::Real],
                            demands: vec![millrace_execution_ir::dynamics::Demand {
                                entry: *rate,
                                guard: None,
                                shape: millrace_execution_ir::dynamics::OutputShape::Scalar,
                            }],
                        });

                        let shared = shared.as_ref().map(|group| {
                            let digest = Sha256::digest(format!("{prefix}.{group}"));

                            u64::from_le_bytes(digest[..8].try_into().unwrap())
                        });

                        Source::Hazard { kernel, inputs, shared, adapter }
                    }
                };

                (name, source)
            }
        };

        if matches!(h.clock, Some(TriggerIr::Periodic { .. })) {
            name = disambiguate(m.repetitions, name)
        }

        let stop_before = self.stop_before.remove(&name);

        s.routes.push(RouteIr {
            name,
            source: m.actor,
            recipient: m.actor,
            event: "std.time.Occurrence".into(),
            fields: vec![],
            validity: None,
            ordered: false,
            call: None,
            actions: vec![],
        });

        m.timers.push(Clock {
            route,
            source,
            stop_before,
            grouped: !self.scalar,
            budget: self.burst_limit.unwrap_or(u64::MAX),
        });

        Ok(route)
    }
}

// Two equal periods still denote two distinct activation sites.
fn disambiguate(repetitions: &mut Map<String, usize>, name: String) -> String {
    let count = repetitions.entry(name.clone()).or_default();

    *count += 1;

    if *count == 1 {
        name
    } else {
        format!("{name}#{count}")
    }
}
