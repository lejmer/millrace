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

    progress.run(out, |progress, mut out| {
        let loaded = match &command {
            Command::Check { files, .. } => load_with_progress(w, files, |i, file| {
                if i == 0 || verbose {
                    progress.phase(&mut out, Phase::Compiling, &file.to_string_lossy())?;
                }

                Ok(())
            }),
            Command::Verify { package, .. } => {
                progress.phase(&mut out, Phase::Verifying, &path)?;

                let bytes = std::fs::read(package).map_err(Problem::file(package))?;

                *w = Workspace::load_package(&bytes).map_err(Problem::file(package))?;

                Ok(())
            }
            _ => unreachable!(),
        };

        match loaded {
            Ok(()) => {}
            Err(Problem::Reports(bag)) => return publish(w, &settings.dataset, kind, bag),
            Err(error) => return Err(error),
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

        let diagnostics = publish(w, &settings.dataset, kind, diagnostics)?;

        Report::new(w, settings, renderer).checked(
            &mut out,
            total,
            diagnostics.iter().count(),
            matches!(command, Command::Verify { .. }),
        )?;

        Ok(diagnostics)
    })
}

fn publish(
    w: &Workspace,
    options: &crate::dataset::Options,
    kind: &str,
    diagnostics: DiagnosticBag,
) -> Result<DiagnosticBag> {
    let failed = diagnostics.has_errors();

    // Publish even failed checks, retaining the source diagnostics on a second failure.
    if options.destination.is_some() {
        let status = if failed {
            "failed"
        } else {
            "completed"
        };

        if let Err(cause) = crate::dataset::check::save(options, kind, w, diagnostics.iter(), status) {
            return Err(Problem::Publication { reports: diagnostics, cause: Box::new(cause) });
        }
    }

    if failed {
        return Err(Problem::Reports(diagnostics));
    }

    Ok(diagnostics)
}
