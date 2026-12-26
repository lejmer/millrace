use super::{Command, Problem, Result, Workspace, backend, entry, load, paths, publish};
use millrace_frontend::research::Job;
use std::io::{self, Write};

pub(super) fn execute(w: &mut Workspace, cmd: Command, out: &mut impl Write) -> Result<()> {
    let Command::Research { input, manifest, emit, assumptions } = cmd else {
        unreachable!()
    };

    load(w, paths(input))?;

    let bytes = std::fs::read(&manifest).map_err(Problem::file(&manifest))?;
    let job: Job = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&manifest)(e.into()))?;
    let site = w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span();

    if let Some(query) = assumptions {
        let context = job.context;
        let catalog = w.research_catalogue(&entry(w), job, site)?;
        let rows: Vec<_> = catalog.search(context, &query).collect();

        serde_json::to_writer(&mut *out, &rows).map_err(io::Error::other)?;
        writeln!(out)?;

        return Ok(());
    }

    let report = w.research(&entry(w), job, &backend(), site)?;

    if let (Some(path), Some(source)) = (emit, report.source.as_ref()) {
        publish(&path, |f| f.write_all(source.as_bytes())).map_err(Problem::file(&path))?;
    }

    serde_json::to_writer(&mut *out, &report).map_err(io::Error::other)?;
    writeln!(out)?;

    Ok(())
}
