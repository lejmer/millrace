//! Validate source and packaged modules through the same diagnostic queries.
use super::{Command, DiagnosticBag, Problem, Result, Workspace, load_with_progress};
use crate::{
    presentation::{Count, Monitor, Phase},
    report::Renderer,
    run::Report,
};
use std::io::Write;

pub(super) fn execute(
    w: &mut Workspace,
    command: Command,
    out: &mut impl Write,
    renderer: &Renderer,
) -> Result<DiagnosticBag> {
    let (kind, entry, settings) = match &command {
        Command::Check { files, presentation } => ("check", &files[0], presentation),
        Command::Verify { package, presentation } => ("verify", package, presentation),
        _ => unreachable!(),
    };

    let path = entry.to_string_lossy();
    let verbose = settings.feedback.verbose > 0;
    let mut progress = Monitor::new(settings, renderer.locale, renderer.color, renderer.format);

    progress.start(out, kind, &path)?;

    let result = progress.run(out, |progress, mut out| {
        match &command {
            Command::Check { files, .. } => load_with_progress(w, files, |i, file| {
                if i == 0 || verbose {
                    progress.phase(&mut out, Phase::Compiling, &file.to_string_lossy())?;
                }

                Ok(())
            })?,
            Command::Verify { package, .. } => {
                progress.phase(&mut out, Phase::Verifying, &path)?;

                let bytes = std::fs::read(package).map_err(Problem::file(package))?;

                *w = Workspace::load_package(&bytes).map_err(Problem::file(package))?;
            }
            _ => unreachable!(),
        }

        let total = w.authored_files().count();
        let mut completed = 0;
        let mut bags = vec![];

        if !verbose {
            progress.phase(&mut out, Phase::Checking, &path)?;
        }

        for (id, file) in w.files() {
            let authored = !w.is_embedded(id);

            if verbose && authored {
                progress.phase(&mut out, Phase::Checking, file.origin())?;
            }

            bags.push(w.diagnostics(id, &|| false).unwrap());

            if authored {
                completed += 1;
                progress.update(&mut out, Count::Files { completed, total })?;
            }
        }

        let diagnostics = DiagnosticBag::merge(&bags);

        if diagnostics.has_errors() {
            return Err(Problem::Reports(diagnostics));
        }

        Report::new(w, settings, renderer).checked(
            &mut out,
            total,
            diagnostics.iter().count(),
            matches!(command, Command::Verify { .. }),
        )?;

        Ok(diagnostics)
    });

    if settings.dataset.destination.is_some() {
        match &result {
            Ok(rows) => crate::dataset::check::save(&settings.dataset, kind, w, rows.iter(), "completed")?,
            Err(Problem::Reports(rows)) => {
                crate::dataset::check::save(&settings.dataset, kind, w, rows.iter(), "failed")?
            }
            _ => {}
        }
    }

    result
}
