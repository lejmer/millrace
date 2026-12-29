//! Compiler commands share loading, progress and diagnostics.
mod inspection;

use super::{Command, Problem, Result, Workspace, load};
use crate::{
    presentation::{Monitor, Phase},
    report::Renderer,
    run::{self, Report},
};
use millrace_diagnostics::{Issue, IssueKind};
use std::io::Write;

pub(super) fn execute(
    w: &mut Workspace,
    command: Command,
    out: &mut impl Write,
    renderer: &Renderer,
) -> Result<Vec<Issue>> {
    enum Task<'a> {
        Eval(bool),
        Model(run::Request<'a>),
    }

    let (kind, input, name, task) = match &command {
        Command::Eval { input, name, evidence, .. } => ("eval", input, name, Task::Eval(*evidence)),
        Command::Run { input, model, output, bindings, evidence, .. } => (
            "run",
            input,
            model,
            Task::Model(run::Request {
                bindings: Some(bindings),
                selected: output.as_deref(),
                evidence: *evidence,
            }),
        ),
        Command::Inspect { input, target, output, .. } => (
            "inspect",
            input,
            target,
            Task::Model(run::Request {
                bindings: None,
                selected: output.as_deref(),
                evidence: false,
            }),
        ),
        _ => unreachable!(),
    };

    let settings = command.presentation().unwrap();
    let mut progress = Monitor::new(settings, renderer.locale, renderer.color, renderer.format);
    let path = input.file.to_string_lossy();

    progress.start(out, kind, name)?;

    progress.run(out, |progress, mut out| {
        progress.phase(&mut out, Phase::Compiling, &path)?;

        load(w, std::iter::once(&input.file).chain(&input.libraries))?;

        let index = w.index(&|| false).unwrap();
        let module = index.module_for(0).expect("entry module indexed");

        progress.phase(&mut out, Phase::Binding, name)?;

        let def = index.resolve(module, name).and_then(|s| index.node(&s)).ok_or_else(|| {
            if matches!(command, Command::Inspect { .. }) {
                return Problem::UnknownInspectionTarget(name.clone());
            }

            let site = index.tree(module).unwrap().roots().next().unwrap().span();

            Issue::source(site, IssueKind::Unknown, name.as_str()).into()
        })?;

        let site = def.name().unwrap_or(def).span();

        use millrace_syntax::Kind as K;

        if let Command::Inspect { output, .. } = &command
            && def.kind() != K::Model
        {
            if !matches!(def.kind(), K::Experiment | K::Query | K::Hypothesis) {
                let keyword = def
                    .significant()
                    .find(|token| token.token_kind() != Some(millrace_syntax::TokenKind::Export))
                    .expect("indexed declaration has a keyword");

                return Err(Problem::UnsupportedInspectionTarget {
                    name: name.clone(),
                    keyword: keyword.text().to_owned(),
                    site,
                });
            }

            if output.is_some() {
                return Err(Problem::StudyOutput);
            }

            progress.phase(&mut out, Phase::Inspecting, name)?;

            let bound = w
                .study(module, name, &|| false)
                .unwrap()
                .ok_or_else(|| Issue::new(site, IssueKind::TypeMismatch))??;

            let plan = millrace_host::empirical::inspection::inspect(w, name, &bound.study, 0, usize::MAX, &|| false)?;
            let ui = crate::presentation::findings::Report::new(settings, renderer);

            if let Some(path) = &settings.dataset.destination {
                progress.phase(&mut out, Phase::Saving, &path.to_string_lossy())?;
            }

            progress.pause();
            inspection::render(&ui, plan, &mut out)?;

            return Ok(vec![]);
        }

        let report = Report::new(w, settings, renderer);
        let target = run::Target { name, module, site, def };

        match task {
            Task::Eval(evidence) => {
                progress.phase(&mut out, Phase::Evaluating, name)?;

                if matches!(command, Command::Eval { solve: true, .. }) {
                    let solution = millrace_host::computation::solve(w, module, name, site, &|| false)?;

                    return report.solved(&mut out, target, &solution);
                }

                let result = w.evaluate_with_evidence(module, name)?;

                report.evaluated(&mut out, target, &result, evidence)
            }
            Task::Model(request) => {
                let result = w
                    .model(module, name, &|| false)
                    .unwrap()
                    .ok_or_else(|| Issue::source(site, IssueKind::TypeMismatch, name.as_str()))?;

                let model = result.as_ref().as_ref().map_err(Clone::clone)?;

                run::model(model, target, request, report, progress, &mut out)
            }
        }
    })
}
