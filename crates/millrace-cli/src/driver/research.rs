use super::{Command, Problem, Result, Workspace, backend, entry, load, paths, publish};
use crate::{
    presentation::{
        Monitor, Phase,
        findings::{Report, clean},
    },
    report::Renderer,
};
use millrace_frontend::research::{Job, Stage};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

mod human;

#[derive(Serialize)]
struct Evidence {
    executable_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    observations_sha256: Option<String>,
    #[serde(flatten)]
    report: millrace_frontend::research::Report,
}

fn executable_digest() -> io::Result<String> {
    let mut executable = std::fs::File::open(std::env::current_exe()?)?;
    let mut digest = Sha256::new();

    io::copy(&mut executable, &mut digest)?;

    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn execute(w: &mut Workspace, cmd: Command, out: &mut impl Write, renderer: &Renderer) -> Result<()> {
    let Command::Research {
        presentation,
        input,
        manifest,
        observations,
        emit,
        assumptions,
    } = cmd
    else {
        unreachable!()
    };

    let manifest = manifest.unwrap_or_else(|| input.file.with_extension("json"));
    let file = clean(&input.file.to_string_lossy());
    let dataset = &presentation.dataset;
    let ui = Report::new(&presentation, renderer);
    let mut monitor = Monitor::new(&presentation, renderer.locale, renderer.color, renderer.format);

    monitor.start(out, "research", &file)?;

    monitor.run(out, |progress, mut out| {
        progress.phase(&mut out, Phase::Compiling, &file)?;
        load(w, paths(input))?;

        let bytes = std::fs::read(&manifest).map_err(Problem::file(&manifest))?;
        let mut job: Job = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&manifest)(e.into()))?;

        let site = w
            .parse(0, &|| false)
            .unwrap()
            .unwrap()
            .tree
            .roots()
            .next()
            .map(|n| n.span())
            .unwrap_or_else(|| w.source(0).unwrap().span(0..0).unwrap());

        let name = clean(&job.model);

        progress.phase(&mut out, Phase::Checking, &name)?;

        if let Some(query) = assumptions {
            let context = job.context;
            let catalog = w.research_catalogue(&entry(w), job, site)?;
            let rows: Vec<_> = catalog.search(context, &query).collect();

            if let Some(path) = &dataset.destination {
                progress.phase(&mut out, Phase::Saving, &clean(&path.to_string_lossy()))?;
                crate::dataset::research::catalogue(dataset, w, &bytes, &query, &rows)?;
            }

            return Ok(ui.render(&mut out, &rows, |mut out| human::catalogue(&mut out, &ui, &name, &rows))?);
        }

        let observations_sha256 = if let Some(path) = observations {
            progress.phase(&mut out, Phase::Preparing, &clean(&path.to_string_lossy()))?;

            let series = job
                .dataset
                .as_mut()
                .ok_or_else(|| millrace_diagnostics::Issue::new(site, millrace_diagnostics::IssueKind::Missing))?;

            let digest = millrace_host::empirical::proxy::attach(series, &path, site, &|| false)?;

            Some(super::hex(&digest))
        } else {
            None
        };

        let mut output = Ok(());

        let report = w.research_with_progress(&entry(w), job, &backend(), site, |stage| {
            let phase = match stage {
                Stage::Resolve => Phase::Binding,
                Stage::Evaluate => Phase::Evaluating,
                Stage::Discover => Phase::Searching,
                Stage::Verify => Phase::Checking,
                Stage::Validate => Phase::Testing,
            };

            if output.is_ok() {
                output = progress.phase(&mut out, phase, &name);
            }
        })?;

        output?;

        // Hash only when a consumer will actually receive provenance.
        let executable_sha256 =
            if dataset.destination.is_some() || presentation.format != crate::command::OutputFormat::Human {
                executable_digest()?
            } else {
                String::new()
            };

        if let Some(path) = &dataset.destination {
            progress.phase(&mut out, Phase::Saving, &clean(&path.to_string_lossy()))?;

            crate::dataset::research::save(
                dataset,
                w,
                &bytes,
                &executable_sha256,
                observations_sha256.as_deref(),
                &report,
            )?;
        }

        if let (Some(path), Some(source)) = (&emit, report.source.as_ref()) {
            progress.phase(&mut out, Phase::Saving, &clean(&path.to_string_lossy()))?;
            publish(path, |f| f.write_all(source.as_bytes())).map_err(Problem::file(path))?;
        }

        let evidence = Evidence { report, executable_sha256, observations_sha256 };

        ui.render(&mut out, &evidence, |mut out| {
            human::write(&mut out, &ui, &evidence.report, emit.as_deref())
        })?;

        Ok(())
    })
}
