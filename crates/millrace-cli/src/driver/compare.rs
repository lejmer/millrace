mod paired;
mod study;
mod substitution;

use super::{Command, Problem, Result, publish};
use crate::{
    command::OutputFormat,
    presentation::{
        Monitor, Phase,
        findings::{Report, clean},
    },
    report::Renderer,
};
use millrace_host::Host;
use millrace_protocol::host::{Client, Command as Request, Document, VERSION};
use serde_json::json;
use std::io::{self, Write};

pub(super) fn execute(w: &mut super::Workspace, cmd: Command, out: &mut impl Write, renderer: &Renderer) -> Result<()> {
    let Command::Compare {
        mut presentation,
        left,
        right,
        name,
        steps,
        export,
        pairing,
    } = cmd
    else {
        unreachable!()
    };

    if export.is_some() {
        presentation.format = OutputFormat::Json;
    }

    let ui = Report::new(&presentation, renderer);
    let dataset = &presentation.dataset;
    let mut monitor = Monitor::new(&presentation, renderer.locale, renderer.color, renderer.format);

    if name.is_none() {
        let experiment = right.as_ref().map(|v| v.to_string_lossy());

        monitor.start(out, "compare", &clean(&left.to_string_lossy()))?;

        return monitor.run(out, |progress, mut out| {
            let result = paired::run(w, &left, experiment.as_deref(), pairing, &ui, progress, &mut out)?;

            if let Some(path) = export {
                publish(&path, |file| crate::presentation::line(file, &result)).map_err(Problem::file(&path))?;
            } else {
                ui.render(&mut out, &result, |mut out| {
                    paired::write(&mut out, &ui, &result.comparison)?;

                    if let Some(a) = &result.audit {
                        substitution::write(&mut out, &ui, a)?;
                    }

                    Ok(())
                })?;
            }

            Ok(())
        });
    }

    let right = right.expect("required study revision");
    let name = name.expect("required study name");

    monitor.start(out, "compare", &clean(&name))?;

    monitor.run(out, |progress, mut out| {
        let (mut host, grant) = Host::open(None, 64 << 20, 256)?;

        if presentation.format == OutputFormat::Human {
            host.set_study_locale(ui.locale);
        }

        let owner = Client::from_grant(grant)?;
        let mut ask = |cmd: &Request| owner.invoke(cmd, |frame| Ok(host.request(frame)));
        let mut hashes = Vec::new();
        let mut revisions = Vec::new();

        for (base, path) in [&left, &right].into_iter().enumerate() {
            progress.phase(&mut out, Phase::Compiling, &clean(&path.to_string_lossy()))?;

            let text = std::fs::read_to_string(path).map_err(Problem::file(path))?;

            if dataset.destination.is_some() {
                hashes.push(crate::dataset::digest(text.as_bytes()));
            }

            let files = vec![Document { uri: path.to_string_lossy().into_owned(), text }];

            revisions.push(ask(&Request::Build { base: base as u32, files, manifest: None })?);
        }

        progress.phase(&mut out, Phase::Comparing, &clean(&name))?;

        let comparison = ask(&Request::CompareStudies {
            left: 1,
            right: 2,
            name: name.clone(),
            steps: steps.get(),
        })?;

        let result = json!({
            "v": VERSION, "name": name, "steps": steps.get(), "revisions": revisions,
            "left": left, "right": right, "comparison": comparison
        });

        if dataset.destination.is_some() {
            progress.phase(&mut out, Phase::Saving, &clean(&name))?;
            crate::dataset::compare::save(dataset, &result, &hashes)?;
        }

        let emit = |writer: &mut dyn Write| -> io::Result<()> {
            serde_json::to_writer(&mut *writer, &result).map_err(io::Error::other)?;

            writeln!(writer)
        };

        if let Some(path) = export {
            publish(&path, |file| emit(file)).map_err(Problem::file(&path))?;
        } else {
            ui.render(&mut out, &result, |mut out| study::write(&mut out, &ui, &result))?;
        }

        Ok(())
    })
}
