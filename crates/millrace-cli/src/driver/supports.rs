//! The workflow owns preparation, frontier advancement and checkpoint
//! publication. Renderers only receive immutable observations.
mod estimate;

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

    let atomic_json =
        presentation.format == OutputFormat::Json && matches!(command, Command::Study { save: Some(_), .. });

    progress.run(out, |progress, mut out| {
        if !atomic_json {
            return run(w, command, &mut out, renderer, progress);
        }

        // Avoid publishing a partial document on checkpoint conflicts.
        let mut stage = tempfile::tempfile()?;
        let diagnostics = run(w, command, &mut stage, renderer, progress)?;

        stage.rewind()?;
        io::copy(&mut stage, out)?;

        Ok(diagnostics)
    })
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
        estimate,
        as_of,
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

    let root = input
        .file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();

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

    if let Some(target) = estimate {
        let request = estimate::Request {
            root: &root,
            study,
            name: &name,
            target: &target,
            as_of,
        };

        let report = crate::presentation::findings::Report::new(&presentation, renderer);

        request.run(w, out, progress, &report)?;

        return Ok(vec![]);
    }

    let resolved = millrace_host::empirical::prepare(&root, study, &|| false)?;
    let study = resolved.as_ref();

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

    let mut tables = crate::study::Tables::new(&presentation.dataset)?;
    let digest = (save.is_some() || resume.is_some()).then(|| revision(w, &name));

    if let Some(path) = &resume {
        progress.phase(out, Phase::Restoring, &path.to_string_lossy())?;

        let bytes = std::fs::read(path).map_err(Problem::file(path))?;

        if presentation.dataset.destination.is_some() {
            tables.resumed_from = Some(crate::dataset::digest(&bytes));
        }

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

    let mut output = Output::new(&presentation, renderer, assumptions, explain);
    let mut summary = Summary::new(&report);

    output.begin(out, &view, &report)?;

    for (index, case) in report.cases.iter().enumerate() {
        let item = Item::Case(index, case);

        tables.item(&view, item)?;
        output.item(out, &view, item)?;
    }

    if let Finding::Derived(d) = &report.finding {
        let item = Item::Derivation(d);

        tables.item(&view, item)?;
        output.item(out, &view, item)?;
    }

    if let Finding::Frontier(f) = &mut report.finding {
        progress.phase(out, Phase::Searching, &name)?;

        let mut remaining = budget.subsets;

        while remaining > 0 && !f.search.complete() {
            let visits = remaining.min(256);

            f.search.try_advance(visits, &|| false, |proof| -> Result<()> {
                progress.pause();

                let item = Item::Proof(&proof, &f.witnesses);

                tables.item(&view, item)?;
                output.item(out, &view, item)?;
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

            if presentation.dataset.destination.is_some() {
                tables.checkpoint = Some(crate::dataset::digest(&bytes));
            }

            publish(path, |file| file.write_all(&bytes)).map_err(Problem::file(path))?;
            summary.checkpoint = Some(path.to_string_lossy().into_owned());
        }
    }

    tables.finish(&presentation.dataset, &view, &report.finding, &summary, &report.diagnostics)?;
    output.finish(out, &view, &summary, &report.diagnostics)?;

    Ok(report.diagnostics)
}
