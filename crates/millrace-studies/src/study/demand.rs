//! Compile demand separately for each phase and arm. Cache prepared
//! kernels on first demand. Reuse mutable workers only inside one run.
use super::{Backend, BoundModel, Case, Cases, Code, E, Inputs, Issue, ModelProgram, Read, RootId, Study, Test};
use crate::{ActivationWorker, PreparedActivation};
use millrace_model_ir::study::{Arm, Obligation, Term};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum Phase {
    Sample(usize, Test),
    Check(Obligation),
    Information(usize),
    Filter(Test),
    Result,
}

type Cache<'a> = OnceCell<Result<PreparedActivation<'a>, Issue>>;

struct Stage {
    phase: Phase,
    arms: [Option<usize>; 2],
}

pub(super) struct Schedule<'a> {
    model: &'a BoundModel,
    study: &'a Study,
    stages: Vec<Stage>,
    programs: Vec<(ModelProgram<'a>, Arm)>,
    backend: &'a dyn Backend,
    cases: &'a Cases,
    fixed: Inputs,
}

pub(super) struct Run<'s, 'a> {
    schedule: &'s Schedule<'a>,
    cache: Vec<Cache<'s>>,
}

impl<'a> Schedule<'a> {
    pub(super) fn prepare(&self) -> Run<'_, 'a> {
        Run {
            schedule: self,
            cache: (0..self.programs.len()).map(|_| OnceCell::new()).collect(),
        }
    }
}

pub(super) struct Workers<'w> {
    kernels: Vec<Option<ActivationWorker<'w>>>,
    guards: Vec<bool>,
    flow: super::information::Scratch,
}

pub(super) fn compile<'a>(
    safety: &super::InformationPlan<'a>,
    cases: &'a Cases,
    backend: &'a dyn Backend,
) -> Result<Schedule<'a>, Issue> {
    let model = safety.model;
    let study = safety.study;

    let conditions = |post| {
        study
            .requirements
            .iter()
            .filter(move |o| o.post == post)
            .copied()
            .map(Phase::Check)
    };

    let restrictions = |post| {
        safety
            .residual()
            .filter(move |&i| study.information[i].post == post)
            .map(Phase::Information)
    };

    let phases = study
        .guards
        .iter()
        .copied()
        .enumerate()
        .map(|(i, t)| Phase::Sample(i, t))
        .chain(restrictions(false))
        .chain(conditions(false))
        .chain(study.filters.iter().copied().map(Phase::Filter))
        .chain(restrictions(true))
        .chain([Phase::Result])
        .chain(conditions(true));

    let paired = !cases.treatment.is_empty();
    let separate = paired && (model.computation.is_some() || model.contracts.iter().any(|c| c.fixed));
    let mut keys = BTreeMap::new();
    let mut programs = vec![];

    let stages = phases
        .map(|phase| {
            let mut terms = Vec::new();
            let mut add = |test: Test| terms.extend([test.left, test.right]);

            match phase {
                Phase::Sample(_, t) | Phase::Filter(t) => add(t),
                Phase::Information(_) => {}
                Phase::Check(o) => add(o.predicate),
                Phase::Result => {
                    if let Some(t) = study.target {
                        add(t)
                    }

                    for candidate in &study.candidates {
                        add(candidate.predicate)
                    }

                    for &(_, read, _) in &study.records {
                        terms.push(Term { arm: Arm::Shared, read });
                    }
                }
            }

            let mut arm = |which: Arm| -> Result<Option<usize>, Issue> {
                let roots: BTreeSet<RootId> = terms
                    .iter()
                    .filter(|t| t.arm == Arm::Shared || t.arm == which)
                    .filter_map(|t| {
                        if let Read::Output(i) = t.read {
                            Some(i)
                        } else {
                            None
                        }
                    })
                    .collect();

                if roots.is_empty() {
                    return Ok(None);
                }

                let side = if separate {
                    which
                } else {
                    Arm::Shared
                };

                let key = (side as u8, roots.into_iter().collect::<Vec<_>>());

                if let Some(&id) = keys.get(&key) {
                    return Ok(Some(id));
                }

                let id = programs.len();

                programs.push((ModelProgram::compile(model, &key.1, study.site)?, side));
                keys.insert(key, id);

                Ok(Some(id))
            };

            let arms = [
                arm(Arm::Baseline)?,
                if paired {
                    arm(Arm::Treatment)?
                } else {
                    None
                },
            ];

            Ok(Stage { phase, arms })
        })
        .collect::<Result<Vec<_>, Issue>>()?;

    let fixed = cases
        .fixed
        .iter()
        .filter(|(k, _)| !cases.treatment.contains_key(k))
        .map(|(&k, &v)| (k, v))
        .collect();

    Ok(Schedule {
        model,
        study,
        stages,
        programs,
        backend,
        cases,
        fixed,
    })
}

impl Run<'_, '_> {
    pub(super) fn workers(&self, guards: usize) -> Workers<'_> {
        Workers {
            kernels: self.cache.iter().map(|_| None).collect(),
            guards: vec![false; guards],
            flow: Default::default(),
        }
    }

    pub(super) fn evaluate<'w>(&'w self, case: &mut Case, workers: &mut Workers<'w>) -> Result<bool, Issue> {
        let guards = &mut workers.guards;
        let s = self.schedule;

        for stage in &s.stages {
            if let Phase::Check(o) = stage.phase
                && let Some(i) = o.guard
                && !guards[i]
            {
                continue;
            }

            for (i, trial) in std::iter::once(&mut case.baseline).chain(case.treatment.as_mut()).enumerate() {
                let Some(id) = stage.arms[i] else {
                    continue;
                };

                let worker = if let Some(w) = &mut workers.kernels[id] {
                    w
                } else {
                    let activation = self.cache[id]
                        .get_or_init(|| {
                            let (program, arm) = &s.programs[id];

                            match arm {
                                Arm::Shared => program.prepare_with_fixed(s.backend, &s.fixed),
                                Arm::Baseline => program.prepare_with_fixed(s.backend, &s.cases.fixed),
                                Arm::Treatment => {
                                    let mut fixed = s.cases.fixed.clone();

                                    fixed.extend(&s.cases.treatment);

                                    program.prepare_with_fixed(s.backend, &fixed)
                                }
                            }
                        })
                        .as_ref()
                        .map_err(Clone::clone)?;

                    workers.kernels[id].insert(activation.worker())
                };

                let outputs = worker.evaluate(&trial.inputs)?;

                if trial.outputs.is_empty() {
                    trial.outputs = outputs;
                } else {
                    trial.outputs.extend(outputs);
                }
            }

            match stage.phase {
                Phase::Sample(i, t) => guards[i] = case.test(t)?,
                Phase::Information(i) => {
                    let check = &s.study.information[i];

                    if check.guard.is_none_or(|g| guards[g]) {
                        super::information::enforce(s.model, s.study, case, check, &mut workers.flow)?;
                    }
                }
                Phase::Check(o) => {
                    if o.mandatory && (s.cases.interval.is_some() || s.cases.count != 1) {
                        return Err(Issue::new(o.predicate.site, E::Existing(Code::UnprovenRequirement)));
                    }

                    if !case.test(o.predicate)? {
                        return Err(Issue::new(o.predicate.site, E::Existing(Code::RequirementViolated)));
                    }
                }
                Phase::Filter(t) => {
                    if !case.test(t)? {
                        return Ok(false);
                    }
                }
                Phase::Result => {}
            }
        }

        Ok(true)
    }
}
