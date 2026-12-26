//! Compiler commands share loading, progress and diagnostics.
use super::{Command, Result, Workspace, load};
use crate::{
    presentation::{Count, Monitor, Phase},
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
    let (kind, file, name) = match &command {
        Command::Check { files, .. } => ("check", &files[0], None),
        Command::Run { selection, .. } => ("run", &selection.input.file, Some(&selection.model)),
        Command::Inspect { selection, .. } => ("inspect", &selection.input.file, Some(&selection.model)),
        Command::Eval { input, name, .. } => ("eval", &input.file, Some(name)),
        _ => unreachable!(),
    };

    let settings = command.presentation().unwrap();
    let mut progress = Monitor::new(settings, renderer.locale, renderer.color, renderer.format);
    let path = file.to_string_lossy();

    progress.start(out, kind, name.map_or(&path, String::as_str))?;

    let result = progress.run(out, |progress, mut out| {
        progress.phase(&mut out, Phase::Compiling, &path)?;

        enum Task<'a> {
            Eval(bool),
            Model(run::Request<'a>),
        }

        let (input, name, task) = match &command {
            Command::Check { files, presentation } => {
                let total = files.len();

                super::load_with_progress(w, files, |i, file| {
                    if i > 0 && presentation.verbose > 0 {
                        progress.phase(&mut out, Phase::Compiling, &file.to_string_lossy())?;
                    }

                    Ok(())
                })?;

                progress.phase(&mut out, Phase::Checking, &path)?;

                let mut completed = 0;

                let reports = super::diagnostics(w, |id| {
                    if !w.is_embedded(id) {
                        completed += 1;
                        progress.update(&mut out, Count::Files { completed, total })?;

                        if presentation.verbose > 0 && completed < total {
                            progress.phase(&mut out, Phase::Checking, &files[completed].to_string_lossy())?;
                        }
                    }

                    Ok(())
                })?;

                let report = Report::new(w, presentation, renderer);

                report.checked(&mut out, total, reports.len())?;

                return Ok(reports);
            }
            Command::Eval { input, name, evidence, .. } => (input, name, Task::Eval(*evidence)),
            Command::Run { selection, bindings, evidence, .. } => (
                &selection.input,
                &selection.model,
                Task::Model(run::Request {
                    bindings: Some(bindings),
                    selected: selection.output.as_deref(),
                    evidence: *evidence,
                }),
            ),
            Command::Inspect { selection, .. } => (
                &selection.input,
                &selection.model,
                Task::Model(run::Request {
                    bindings: None,
                    selected: selection.output.as_deref(),
                    evidence: false,
                }),
            ),
            _ => unreachable!(),
        };

        load(w, std::iter::once(&input.file).chain(&input.libraries))?;

        let index = w.index(&|| false).unwrap();
        let module = index.module_for(0).expect("entry module indexed");

        progress.phase(&mut out, Phase::Binding, name)?;

        let def = index.resolve(module, name).and_then(|s| index.node(&s)).ok_or_else(|| {
            let site = index.tree(module).unwrap().roots().next().unwrap().span();

            Issue::source(site, IssueKind::Unknown, name.as_str())
        })?;

        let site = def.name().unwrap_or(def).span();
        let report = Report::new(w, settings, renderer);
        let target = run::Target { name, module, site, def };

        match task {
            Task::Eval(evidence) => {
                progress.phase(&mut out, Phase::Evaluating, name)?;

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
    });

    if kind == "check" && settings.dataset.destination.is_some() {
        match &result {
            Ok(rows) => crate::dataset::check::save(&settings.dataset, w, rows.iter(), "completed")?,
            Err(super::Problem::Reports(rows)) => {
                crate::dataset::check::save(&settings.dataset, w, rows.iter(), "failed")?
            }
            _ => {}
        }
    }

    result
}
