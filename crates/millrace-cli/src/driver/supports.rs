//! The workflow owns preparation, frontier advancement and checkpoint
//! publication. Renderers only receive immutable observations.
mod calibration;
mod estimate;
mod forecast;
mod objective;

use super::{Command, Problem, Result, Workspace, backend, entry, hex, load, paths, publish};
use crate::command::StudyJob;
use crate::{
    command::OutputFormat,
    presentation::{Count, Monitor, Phase},
    report::Renderer,
    study::{Item, Outcome, Output, Summary, View},
};
use millrace::inference::Search;
use millrace::study::{self, Budget, Finding, Progress, Request};
use millrace_diagnostics::{DiagnosticCode, Issue, IssueKind};
use millrace_host::empirical::bundle::{Capture, Replay, Selection};
use sha2::{Digest, Sha256};
use std::io::{self, Seek, Write};

impl StudyJob {
    fn selection(&self) -> Selection<'_> {
        if let Some(target) = &self.estimate {
            Selection::Training(target.rsplit_once('.').map_or("", |(id, _)| id))
        } else if let Some(id) = &self.calibrate {
            match &self.rates {
                Some(curve) => Selection::Market { chain: id, curve },
                None => Selection::Training(id),
            }
        } else {
            Selection::Bindings
        }
    }
}

struct Projection<'a> {
    root: &'a std::path::Path,
    study: &'a study::Study,
    name: &'a str,
    target: &'a str,
    as_of: Option<u64>,
}

impl<'a> Projection<'a> {
    fn training(
        &self,
        selection: &str,
    ) -> Result<(
        &'a millrace_model_ir::data::Partition,
        millrace_host::empirical::Training<'a>,
        u64,
    )> {
        let missing = || Issue::new(self.study.site, IssueKind::Missing);

        let (sample, partition) = selection.split_once('.').ok_or_else(missing)?;

        let selected = self
            .study
            .samples
            .get(sample)
            .and_then(|s| s.get(partition))
            .ok_or_else(missing)?;

        let tick = self.as_of.unwrap_or_else(|| selected.end.saturating_sub(1));
        let cutoff = millrace_symbols::dynamics::Time::new(tick, 0);

        let training =
            millrace_host::empirical::Training::open(self.root, self.study, sample, partition, cutoff, &|| false)?;

        Ok((selected, training, tick))
    }
}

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

fn support_revision(w: &Workspace, name: &str, study: &study::Study) -> [u8; 32] {
    let mut hash = Sha256::new().chain_update(revision(w, name));

    // A changed vintage can induce the very same predicate partition.
    // Bind the cursor to the captured inputs before accepting that table.
    hash.update(b"\0prepared observations\0");

    for (port, (producer, _)) in &study.producers {
        if let study::Producer::Observation { query, evidence: Some(reading) } = producer {
            hash.update(port.0.to_le_bytes());
            hash.update(query.decision.to_le_bytes());
            hash.update(reading.fingerprint);
            hash.update((reading.observations.len() as u64).to_le_bytes());

            for row in reading.observations.iter() {
                hash.update(row.event.to_le_bytes());
                hash.update(row.sequence.to_le_bytes());
                hash.update(row.available.to_le_bytes());
                hash.update(row.revision.to_le_bytes());
            }
        }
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

    let mut progress = Monitor::new(presentation, renderer);

    progress.start(out, "study", name)?;

    let atomic_json = presentation.format == OutputFormat::Json
        && matches!(
            command,
            Command::Study { save: Some(_), .. } | Command::Study { bundle: Some(_), .. }
        );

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
        job,
        bundle,
        input_root,
        embed_inputs,
        pause_after,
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

    let replay = if input.file.extension().is_some_and(|ext| ext == "mrb") {
        let invalid = || Problem::file(&input.file)(io::ErrorKind::InvalidInput.into());

        if !input.libraries.is_empty()
            || bundle.is_some()
            || save.is_some()
            || resume.is_some()
            || job.estimate.is_some()
            || job.calibrate.is_some()
            || job.branches.is_some()
            || job.steps.get() != 1024
        {
            return Err(invalid());
        }

        let reader = std::fs::File::open(&input.file).map_err(Problem::file(&input.file))?;

        let (workspace, replay) = Replay::<StudyJob, _>::open(reader, &name).map_err(Problem::file(&input.file))?;

        *w = workspace;

        Some(replay)
    } else {
        if input_root.is_some()
            || bundle
                .as_ref()
                .is_some_and(|p| p.extension().is_none_or(|ext| ext != "mrb") || p.exists())
        {
            let path = bundle.as_ref().unwrap_or(&input.file);

            return Err(Problem::file(path)(
                if path.exists() && bundle.is_some() {
                    io::ErrorKind::AlreadyExists
                } else {
                    io::ErrorKind::InvalidInput
                }
                .into(),
            ));
        }

        load(w, paths(input))?;

        None
    };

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

    let (capture, job) = if let Some(replay) = replay {
        let stored = replay.job().clone();

        if stored.estimate.is_some() && stored.calibrate.is_some()
            || stored.objective.is_some() && (stored.estimate.is_none() || stored.score.is_some())
            || !(2..=9007199254740992).contains(&stored.paths)
        {
            return Err(Issue::new(study.site, IssueKind::InvalidCall).into());
        }

        let (capture, request) = replay.install(study, stored.selection(), input_root.as_deref(), &|| false)?;

        (Some(capture), request)
    } else {
        let capture = bundle
            .as_ref()
            .map(|_| Capture::new(study, job.selection(), &root, &|| false))
            .transpose()?;

        (capture, job)
    };

    let (root, study) = capture.as_ref().map_or((root.as_path(), study), |c| (c.root(), c.study()));

    let finish = |progress: &mut Monitor, out: &mut _| -> Result<()> {
        if let (Some(path), Some(capture)) = (&bundle, &capture) {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;

            publish(path, |file| capture.write(w, &name, &job, embed_inputs, file, &|| false))
                .map_err(Problem::file(path))?;
        }

        Ok(())
    };

    let StudyJob {
        steps,
        branches,
        estimate,
        objective,
        score,
        schedule,
        calibrate,
        rates,
        rate_model,
        terms,
        paths: samples,
        seed,
        as_of,
    } = job.clone();

    if (study.request != Request::Supports
        && calibrate.is_none()
        && (branches.is_some() || resume.is_some() || save.is_some()))
        || (calibrate.is_some() && (save.is_some() != pause_after.is_some()))
        || (rates.is_some() && calibrate.is_none())
        || (rate_model.is_some() && rates.is_none())
        || pause_after.is_some_and(|n| n == 0 || n >= samples || presentation.dataset.destination.is_some())
    {
        return Err(Issue::new(study.site, IssueKind::InvalidCall).into());
    }

    let mut budget = Budget { steps: steps.get(), ..Default::default() };

    if let Some(n) = branches {
        budget.subsets = n.get();
    }

    progress.phase(out, Phase::Preparing, &name)?;

    if let Some(target) = estimate.as_ref().or(calibrate.as_ref()) {
        let request = Projection { root, study, name: &name, target, as_of };

        let report = crate::presentation::findings::Report::new(&presentation, renderer);

        if calibrate.is_some() {
            let config = calibration::Options {
                module: &module,
                terms: terms.as_deref().unwrap_or("terms"),
                samples,
                seed,
                rates: rates.as_deref(),
                rate_model: rate_model.as_deref(),
                pause_after,
                resume: resume.as_deref(),
                save: save.as_deref(),
            };

            request.calibrate(w, out, progress, &report, config)?;
        } else if let Some(objective) = objective {
            request.objective(w, &module, &objective, out, progress, &report)?;
        } else if let Some(outcomes) = score {
            let config = forecast::Options {
                module: &module,
                partition: &outcomes,
                schedule: schedule.as_deref().unwrap_or("schedule"),
            };

            request.forecast(w, out, progress, &report, config)?;
        } else {
            request.estimate(w, out, progress, &report)?;
        }

        finish(progress, out)?;

        return Ok(vec![]);
    }

    let resolved = millrace_host::empirical::prepare(root, study, &|| false)?;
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
    let digest = (save.is_some() || resume.is_some()).then(|| support_revision(w, &name, study));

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

    finish(progress, out)?;

    Ok(report.diagnostics)
}
