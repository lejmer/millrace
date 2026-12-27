//! Feedback goes through the shared monitor. Stdout belongs exclusively
//! to the requested source, even with forced progress or terminal colour.
use super::{Command, Problem, Result, Workspace, entry, load_with_progress, open, paths, publish};
use crate::{
    presentation::{Monitor, Phase},
    report::Renderer,
};
use millrace_frontend::format_tree;
use std::io::Write;

pub(super) fn execute(w: &mut Workspace, command: Command, out: &mut impl Write, renderer: &Renderer) -> Result<()> {
    let (kind, source, feedback) = match &command {
        Command::Fmt { file, feedback } => ("fmt", file, feedback),
        Command::Emit { input, feedback, .. } => ("emit", &input.file, feedback),
        Command::Package { input, feedback, .. } => ("package", &input.file, feedback),
        _ => unreachable!(),
    };

    let verbose = feedback.verbose > 0;
    let mut monitor = Monitor::artifact(feedback, renderer.locale, renderer.color, renderer.format);

    monitor.start(out, kind, &source.to_string_lossy())?;

    let saved = monitor.run(out, |progress, mut out| -> Result<_> {
        let mut load = |w: &mut Workspace, input| {
            load_with_progress(w, paths(input), |i, p| {
                if i == 0 || verbose {
                    progress.phase(&mut out, Phase::Compiling, &p.to_string_lossy())?;
                }

                Ok(())
            })
        };

        match command {
            Command::Fmt { file, .. } => {
                progress.phase(&mut out, Phase::Formatting, &file.to_string_lossy())?;
                open(w, 0, &file)?;

                let parsed = w.parse(0, &|| false).unwrap().unwrap();

                out.write_all(format_tree(&parsed.tree).as_bytes())?;
            }
            Command::Emit { input, name, output, .. } => {
                load(w, input)?;
                progress.phase(&mut out, Phase::Generating, &name)?;

                let generated = w.emit_study(&entry(w), &name)?;

                if let Some(path) = output {
                    progress.phase(&mut out, Phase::Saving, &path.to_string_lossy())?;
                    publish(&path, |f| f.write_all(generated.text.as_bytes())).map_err(Problem::file(&path))?;

                    return Ok(Some(("check", path)));
                } else {
                    out.write_all(generated.text.as_bytes())?;
                }
            }
            Command::Package { input, destination, .. } => {
                load(w, input)?;
                progress.phase(&mut out, Phase::Packaging, &destination.to_string_lossy())?;
                publish(&destination, |file| w.emit_package(file)).map_err(Problem::file(&destination))?;

                return Ok(Some(("verify", destination)));
            }
            _ => unreachable!(),
        }

        Ok(None)
    })?;

    if let Some((command, path)) = saved {
        monitor.suggest(command, &path)?;
    }

    Ok(())
}
