use super::{DynamicPlan, Fault, Flow, HistoryPoint, Solver};
use crate::dynamics::Evidence;

/// Only these fields can change during a speculative interval. A custom
/// history is append-only, so a saved length suffices even for long paths.
pub(super) struct Before {
    value: f64,
    armed: bool,
    history_len: usize,
}

// Keep the cancellation hook reachable during long periods without events.
const STEP_BUDGET: u64 = 1024;

impl Solver<'_> {
    pub(super) fn remember(&mut self, flows: &[Flow]) {
        self.before.clear();

        self.before.extend(flows.iter().map(|f| Before {
            value: f.value,
            armed: f.armed,
            history_len: f.history.len(),
        }));
    }

    pub(super) fn rollback(&self, flows: &mut [Flow]) {
        for (f, old) in flows.iter_mut().zip(&self.before) {
            f.value = old.value;
            f.armed = old.armed;
            f.history.truncate(old.history_len);
        }
    }

    fn first_crossing(plan: &DynamicPlan, flows: &[Flow], start: u64, mut end: u64) -> u64 {
        for &i in &plan.integration.monotone_guards {
            let flow = &flows[i];

            if !flow.hit(flow.anchored_value(end, plan.hz, plan.evolution_start(i))) {
                continue;
            }

            let mut lo = start;

            while end - lo > 1 {
                let mid = lo + (end - lo) / 2;

                if flow.hit(flow.anchored_value(mid, plan.hz, plan.evolution_start(i))) {
                    end = mid;
                } else {
                    lo = mid;
                }
            }
        }

        end
    }

    pub(super) fn integrate(
        &mut self,
        plan: &DynamicPlan,
        flows: &mut [Flow],
        start: u64,
        end: u64,
        evidence: &mut Evidence,
    ) -> Result<u64, Fault> {
        self.hits.clear();

        if flows.is_empty() {
            evidence.accepted_steps = evidence.accepted_steps.checked_add(1).ok_or(Fault::Exhausted)?;

            return Ok(end);
        }

        // Split the shared predictor/corrector interval at handoff.
        // Held coordinates remain readable by coupled processes.
        let end = plan.through.iter().copied().filter(|&t| t > start).fold(end, u64::min);

        let shortest = if plan.through.is_empty() {
            plan.integration.shortest_step
        } else {
            // A dormant high-frequency coordinate must not force tiny
            // prefixes over a long observed history.
            plan.integration
                .groups
                .iter()
                .filter(|g| {
                    plan.integration.members[g.members.clone()]
                        .iter()
                        .any(|&i| start >= plan.evolution_start(i))
                })
                .map(|g| g.max_step)
                .min()
                .unwrap_or(u64::MAX)
        };

        let span = shortest.saturating_mul(STEP_BUDGET);
        let mut target = Self::first_crossing(plan, flows, start, end.min(start.saturating_add(span)));
        let before = *evidence;

        for group in &plan.integration.groups {
            let members = &plan.integration.members[group.members.clone()];

            if !plan.through.is_empty() && members.iter().all(|&i| start < plan.evolution_start(i)) {
                continue;
            }

            let mut now = start;
            let mut steps = 0;
            let mut limit = group.max_step;

            evidence.monitored_on_grid |= group.grid;

            while now < target {
                if steps == STEP_BUDGET {
                    // An adaptive component may discover a tighter limit after
                    // others advanced. One bounded retry always fits, even at
                    // one tick per step. Account for all speculative work.
                    self.rollback(flows);

                    let trials = evidence.coordinate_trials;

                    *evidence = before;
                    evidence.coordinate_trials = trials;

                    return self.integrate(plan, flows, start, start + STEP_BUDGET, evidence);
                }

                let mut step = limit.min(target - now);
                let prior_hits = self.hits.len();

                loop {
                    evidence.coordinate_trials = evidence
                        .coordinate_trials
                        .checked_add(members.len() as u64)
                        .ok_or(Fault::Exhausted)?;

                    let (ok, error) = self.trial(plan, flows, members, now, now + step)?;

                    if ok {
                        evidence.max_local_error = evidence.max_local_error.max(error);
                        break;
                    }

                    self.hits.truncate(prior_hits);

                    if step == 1 {
                        return Err(Fault::Numerical);
                    }

                    evidence.rejected_steps = evidence.rejected_steps.checked_add(1).ok_or(Fault::Exhausted)?;
                    step /= 2;
                    limit = step;
                }

                now += step;
                steps += 1;

                for &i in members {
                    if start >= plan.evolution_start(i) {
                        flows[i].observe(HistoryPoint { tick: now, value: self.trial[i] });
                    }
                }

                if self.hits.len() != prior_hits {
                    // Only the leading grid group can discover an earlier
                    // crossing. All monotone crossings were bracketed above.
                    debug_assert!(group.grid || now == target);
                    target = now;
                }
            }

            evidence.accepted_steps = evidence.accepted_steps.checked_add(steps).ok_or(Fault::Exhausted)?;
        }

        self.hits.sort_unstable();

        Ok(target)
    }
}
