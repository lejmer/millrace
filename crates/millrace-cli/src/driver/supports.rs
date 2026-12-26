//! The workflow owns preparation, frontier advancement and checkpoint
//! publication. Renderers only receive immutable observations.
use super::{Command, Problem, Result, Workspace, backend, entry, load, paths, publish};
use crate::{
    command::OutputFormat,
    presentation::{Count, Monitor, Phase},
    report::Renderer,
    study::{Item, Outcome, Output, Summary, View},
};
use millrace::inference::Search;
use millrace::study::{self, Budget, Finding, Progress, Request};
use millrace_diagnostics::{DiagnosticCode, Issue, IssueKind};
use sha2::{Digest, Sha256};
use std::io::{self, Seek, Write};

fn revision(w: &Workspace, name: &str) -> [u8; 32] {
    let mut hash = Sha256::new()
        .chain_update(b"millrace.written-supports.v1")
        .chain_update((name.len() as u64).to_le_bytes())
        .chain_update(name.as_bytes());

    for (id, file) in w.files() {
        hash.update(id.to_le_bytes());
        hash.update((file.text().len() as u64).to_le_bytes());
        hash.update(file.text().as_bytes());
    }

    hash.finalize().into()
}

pub(super) fn execute(
    w: &mut Workspace,
    command: Command,
    out: &mut impl Write,
    renderer: &Renderer,
) -> Result<Vec<Issue>> {
    let Command::Study { presentation, name, .. } = &command else {
        unreachable!()
    };

    let mut progress = Monitor::new(presentation, renderer.locale, renderer.color, renderer.format);

    progress.start(out, "study", name)?;

    // A failed exclusive checkpoint publication must not leave a partial
    // JSON document. Only this combination needs a disk-backed stage.
    let result = if presentation.format == OutputFormat::Json && matches!(command, Command::Study { save: Some(_), .. })
    {
        let mut stage = tempfile::tempfile()?;

        run(w, command, &mut stage, renderer, &mut progress).and_then(|diagnostics| {
            stage.rewind()?;
            io::copy(&mut stage, out)?;

            Ok(diagnostics)
        })
    } else {
        run(w, command, out, renderer, &mut progress)
    };

    out.flush()?;
    progress.finish(out, result.is_ok())?;

    result
}

fn run(
    w: &mut Workspace,
    command: Command,
    out: &mut impl Write,
    renderer: &Renderer,
    progress: &mut Monitor,
) -> Result<Vec<Issue>> {
    let Command::Study {
        input,
        name,
        steps,
        branches,
        save,
        resume,
        presentation,
        assumptions,
        explain,
    } = command
    else {
        unreachable!()
    };

    progress.phase(out, Phase::Compiling, &input.file.to_string_lossy())?;
    load(w, paths(input))?;

    let module = entry(w);

    progress.phase(out, Phase::Binding, &module)?;

    let bound = w.study(&module, &name, &|| false).unwrap().ok_or_else(|| {
        Issue::source(
            w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span(),
            IssueKind::Unknown,
            &name,
        )
    })??;

    let study = &bound.study;
    let model = bound.model();

    if study.request != Request::Supports && (branches.is_some() || resume.is_some() || save.is_some()) {
        return Err(Issue::new(study.site, IssueKind::InvalidCall).into());
    }

    let mut budget = Budget { steps: steps.get(), ..Default::default() };

    if let Some(n) = branches {
        budget.subsets = n.get();
    }

    progress.phase(out, Phase::Preparing, &name)?;

    let mut writing = Ok(());

    let mut report = study::prepare_observed(model, study, &backend(), budget, &|| false, |event| {
        if writing.is_ok() {
            writing = match event {
                Progress::Evaluating => progress.phase(out, Phase::Running, &name),
                Progress::Deriving => progress.phase(out, Phase::Deriving, &name),
                Progress::Cases { completed, total } => progress.update(out, Count::Cases { completed, total }),
            };
        }
    })?;

    writing?;
    progress.pause();

    let digest = (save.is_some() || resume.is_some()).then(|| revision(w, &name));

    if let Some(path) = &resume {
        progress.phase(out, Phase::Restoring, &path.to_string_lossy())?;

        let bytes = std::fs::read(path).map_err(Problem::file(path))?;
        let invalid = || Issue::new(study.site, IssueKind::Existing(DiagnosticCode::InvalidSupportCursor));

        let Finding::Frontier(mut f) = report.finding else {
            return Err(invalid().into());
        };

        f.search = Search::restore(f.search.into_table(), digest.unwrap(), &bytes).ok_or_else(invalid)?;
        report.finding = Finding::Frontier(f);
    }

    let view = View {
        w,
        module: &module,
        name: &name,
        model,
        study,
        capability: report.capability,
        budget,
        resumed: resume.is_some(),
    };

    let mut output = Output::new(&presentation, renderer.locale, assumptions, explain);
    let mut summary = Summary::new(&report);

    output.begin(out, &view, &report)?;

    for (index, case) in report.cases.iter().enumerate() {
        output.item(out, &view, Item::Case(index, case))?;
    }

    if let Finding::Derived(d) = &report.finding {
        output.item(out, &view, Item::Derivation(d))?;
    }

    if let Finding::Frontier(f) = &mut report.finding {
        progress.phase(out, Phase::Searching, &name)?;

        let mut remaining = budget.subsets;

        while remaining > 0 && !f.search.complete() {
            let visits = remaining.min(256);

            f.search.try_advance(visits, &|| false, |proof| -> Result<()> {
                progress.pause();
                output.item(out, &view, Item::Proof(&proof, &f.witnesses))?;
                summary.supports += 1;

                Ok(())
            })?;

            remaining -= visits;

            if !f.search.complete() {
                progress.update(
                    out,
                    Count::Branches {
                        visited: f.search.visited,
                        supports: summary.supports,
                    },
                )?;
            }
        }

        progress.pause();
        summary.branches = Some(f.search.visited);

        summary.finding = if f.search.complete() {
            Outcome::Supports
        } else {
            report
                .diagnostics
                .push(Issue::new(study.site, IssueKind::Existing(DiagnosticCode::OpenSupportSearch)));

            Outcome::Partial
        };

        if let Some(path) = &save {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;
            out.flush()?;

            let bytes = f.search.checkpoint(digest.unwrap());

            publish(path, |file| file.write_all(&bytes)).map_err(Problem::file(path))?;
            summary.checkpoint = Some(path.to_string_lossy().into_owned());
        }
    }

    output.finish(out, &view, &summary, &report.diagnostics)?;

    Ok(report.diagnostics)
}
