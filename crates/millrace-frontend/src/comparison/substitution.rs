//! Evaluate two versions under both policies with identical innovations.
use super::{Comparison, Experiment, Fault, Issue, Policy, Value, diagnostic};
use millrace_experiments::comparison::{
    Effect, Verdict,
    accuracy::{Errors, Tolerance},
};
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};

#[derive(Default, Serialize, Clone, Copy)]
pub struct Cost {
    pub elapsed_ns: u128,
    pub transitions: u128,
    pub peak_pending: usize,
}

#[derive(Serialize)]
pub struct Check {
    pub name: String,
    pub scale: u8,
    pub unit: Option<String>,
    pub baseline: Option<Effect>,
    pub response: Option<Effect>,
    pub tolerance: Option<Tolerance>,
    pub verdict: Verdict,
}

#[derive(Serialize)]
pub struct Audit {
    pub role: String,
    pub replacement: String,
    pub verdict: Verdict,
    pub checks: Vec<Check>,
    pub reference_cost: Cost,
    pub replacement_cost: Cost,
    pub substituted: Comparison,
}

pub struct Assessment<'a> {
    reference: Experiment<'a>,
    candidate: Experiment<'a>,
    role: String,
    replacement: String,
    tolerances: BTreeMap<String, Tolerance>,
    errors: Vec<Errors>,
    costs: [Cost; 2],
}

impl<'a> Experiment<'a> {
    pub fn substitute(
        self,
        role: String,
        replacement: String,
        tolerances: BTreeMap<String, Tolerance>,
    ) -> Result<Assessment<'a>, Issue> {
        let cx = &self.cx;
        let invalid = || cx.error(Fault::Incompatible);

        if self.report.pairs != 0 || role.is_empty() || replacement.is_empty() {
            return Err(invalid());
        }

        for (name, t) in &tolerances {
            if !t.valid() {
                return Err(Issue::tolerance(cx.site));
            }

            if !self.report.metrics.iter().any(|m| &m.name == name) {
                return Err(Issue::source(cx.site, millrace_diagnostics::IssueKind::Unknown, name));
            }
        }

        let mut manifest = self.arms[0].manifest.clone();
        let economy = manifest["economy"].as_object_mut().ok_or_else(invalid)?;

        let map = economy
            .entry("substitutions")
            .or_insert_with(|| Value::Object(Default::default()))
            .as_object_mut()
            .ok_or_else(invalid)?;

        if map.contains_key(&role) {
            return Err(invalid());
        }

        map.insert(role.clone(), Value::String(replacement.clone()));

        let policy = Policy {
            arm: self.report.alternative.clone(),
            changes: self
                .report
                .changes
                .iter()
                .map(|c| (c.path.clone(), c.alternative.clone()))
                .collect(),
        };

        let mut candidate =
            Experiment::new(cx.workspace, cx.module, cx.site, manifest, policy, Some(self.report.through))?;

        if self.report.explanation.is_some() {
            candidate.explain_first();
        }

        let metrics = &self.report.metrics;

        if candidate.report.metrics.len() != metrics.len()
            || candidate.report.metrics.iter().zip(metrics).any(|(a, b)| {
                a.name != b.name
                    || a.kind != b.kind
                    || a.unit != b.unit
                    || a.scale != b.scale
                    || a.aggregation != b.aggregation
            })
        {
            return Err(invalid());
        }

        let errors = vec![Errors::default(); metrics.len()];

        Ok(Assessment {
            reference: self,
            candidate,
            role,
            replacement,
            tolerances,
            errors,
            costs: Default::default(),
        })
    }
}

impl Assessment<'_> {
    pub fn next_pair(&mut self) -> Result<(), Issue> {
        let timed = |exp: &mut Experiment, cost: &mut Cost| -> Result<_, Issue> {
            let begin = Instant::now();
            let trial = exp.stage()?;

            cost.elapsed_ns += begin.elapsed().as_nanos();

            for run in &trial.paths {
                cost.transitions += u128::from(run.transitions);
                cost.peak_pending = cost.peak_pending.max(run.peak_pending);
            }

            Ok(trial)
        };

        let mut costs = self.costs;

        // Alternate order so that one model does not always pay the first-run cost.
        let (a, b) = if self.reference.report.pairs.is_multiple_of(2) {
            (
                timed(&mut self.reference, &mut costs[0])?,
                timed(&mut self.candidate, &mut costs[1])?,
            )
        } else {
            let b = timed(&mut self.candidate, &mut costs[1])?;

            (timed(&mut self.reference, &mut costs[0])?, b)
        };

        let mut errors = self.errors.clone();

        for (i, s) in errors.iter_mut().enumerate() {
            if let (Some(x), Some(y), Some(u), Some(v)) = (
                a.paths[0].totals.values[i],
                a.paths[1].totals.values[i],
                b.paths[0].totals.values[i],
                b.paths[1].totals.values[i],
            ) {
                s.observe([x, y], [u, v])
                    .map_err(|f| diagnostic(self.reference.cx.site, f, true))?;
            }
        }

        self.reference.commit(a);
        self.candidate.commit(b);
        self.costs = costs;
        self.errors = errors;

        Ok(())
    }

    pub fn finish(self) -> (Comparison, Audit) {
        let reference = self.reference.finish();
        let substituted = self.candidate.finish();
        let mut checks = Vec::new();
        let mut failed = false;
        let mut incomplete = self.tolerances.is_empty();

        for (m, errors) in reference.metrics.iter().zip(self.errors) {
            let baseline = errors.baseline.effect();
            let response = errors.response.effect();
            let tolerance = self.tolerances.get(&m.name).copied();

            let verdict = match (tolerance, baseline, response) {
                (Some(t), Some(base), Some(effect)) if base.pairs == reference.pairs => t.assess(base, effect, m.scale),
                _ => Verdict::Inconclusive,
            };

            if tolerance.is_some() {
                failed |= verdict == Verdict::Different;
                incomplete |= verdict == Verdict::Inconclusive;
            }

            checks.push(Check {
                name: m.name.clone(),
                scale: m.scale,
                unit: m.unit.clone(),
                baseline,
                response,
                tolerance,
                verdict,
            });
        }

        let verdict = if failed {
            Verdict::Different
        } else if incomplete {
            Verdict::Inconclusive
        } else {
            Verdict::Equivalent
        };

        let [reference_cost, replacement_cost] = self.costs;

        (
            reference,
            Audit {
                role: self.role,
                replacement: self.replacement,
                verdict,
                checks,
                reference_cost,
                replacement_cost,
                substituted,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workspace;
    use millrace_source::{SourceRevision, SourceSnapshot};

    #[test]
    fn failure_in_the_fourth_arm_does_not_consume_a_replicate() {
        let src = SourceSnapshot::new(
            SourceRevision { file: 1, revision: 0 },
            "sectors.mr",
            include_str!("../../../../examples/dynamics/sectors.mr"),
        )
        .unwrap();

        let site = src.span(0..6).unwrap();
        let workspace = Workspace::standard().update(src).unwrap();
        let job = serde_json::from_str(include_str!("../../../../examples/dynamics/sectors.json")).unwrap();
        let policy = serde_json::from_str(include_str!("../../../../examples/dynamics/tight.json")).unwrap();
        let mut experiment = Experiment::new(&workspace, "sectors", site, job, policy, None).unwrap();

        experiment.explain_first();

        let mut assessment = experiment
            .substitute("family.consumer".into(), "FixedBasket".into(), BTreeMap::new())
            .unwrap();

        // Simulate an unavailable measurement plan on only the replacement policy arm.
        let saved = assessment.candidate.arms[1].simulation.series.take();

        assert!(assessment.next_pair().is_err());
        assert_eq!(assessment.reference.report.pairs, 0);
        assert!(assessment.reference.report.explanation.as_ref().unwrap().differences.is_empty());
        assert_eq!(assessment.costs[0].transitions, 0);
        assessment.candidate.arms[1].simulation.series = saved;
        assessment.next_pair().unwrap();

        let (reference, audit) = assessment.finish();

        assert_eq!(reference.pairs, 1);
        assert_eq!(audit.substituted.pairs, 1);
        assert_eq!(reference.explanation.unwrap().differences[0].at.tick, 25500);
    }
}
