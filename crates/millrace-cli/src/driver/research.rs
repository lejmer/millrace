use super::{Command, Problem, Result, Workspace, backend, entry, load, paths, publish};
use millrace_frontend::research::Job;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

#[derive(Serialize)]
struct Evidence {
    executable_sha256: String,
    #[serde(flatten)]
    report: millrace_frontend::research::Report,
}

fn executable_digest() -> io::Result<String> {
    let mut executable = std::fs::File::open(std::env::current_exe()?)?;
    let mut digest = Sha256::new();

    io::copy(&mut executable, &mut digest)?;

    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn execute(w: &mut Workspace, cmd: Command, out: &mut impl Write) -> Result<()> {
    let Command::Research { dataset, input, manifest, emit, assumptions } = cmd else {
        unreachable!()
    };

    let manifest = manifest.unwrap_or_else(|| input.file.with_extension("json"));

    load(w, paths(input))?;

    let bytes = std::fs::read(&manifest).map_err(Problem::file(&manifest))?;
    let job: Job = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&manifest)(e.into()))?;
    let site = w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span();

    if let Some(query) = assumptions {
        let context = job.context;
        let catalog = w.research_catalogue(&entry(w), job, site)?;
        let rows: Vec<_> = catalog.search(context, &query).collect();

        if dataset.destination.is_some() {
            crate::dataset::research::catalogue(&dataset, w, &bytes, &query, &rows)?;
        }

        serde_json::to_writer(&mut *out, &rows).map_err(io::Error::other)?;
        writeln!(out)?;

        return Ok(());
    }

    let report = w.research(&entry(w), job, &backend(), site)?;

    let executable_sha256 = executable_digest()?;

    if dataset.destination.is_some() {
        crate::dataset::research::save(&dataset, w, &bytes, &executable_sha256, &report)?;
    }

    if let (Some(path), Some(source)) = (emit, report.source.as_ref()) {
        publish(&path, |f| f.write_all(source.as_bytes())).map_err(Problem::file(&path))?;
    }

    serde_json::to_writer(&mut *out, &Evidence { report, executable_sha256 }).map_err(io::Error::other)?;
    writeln!(out)?;

    Ok(())
}
