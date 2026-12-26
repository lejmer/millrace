use super::{Command, Problem, Result, publish};
use millrace_host::Host;
use millrace_protocol::host::{Client, Command as Request, Document, VERSION};
use serde_json::json;
use std::io::{self, Write};

pub(super) fn execute(cmd: Command, out: &mut impl Write) -> Result<()> {
    let Command::Compare { dataset, left, right, name, steps, export } = cmd else {
        unreachable!()
    };

    let (mut host, grant) = Host::open(None, 64 << 20, 256)?;

    let owner = Client::from_grant(grant)?;
    let mut ask = |cmd: &Request| owner.invoke(cmd, |frame| Ok(host.request(frame)));
    let mut hashes = Vec::new();
    let mut revisions = Vec::new();

    for (base, path) in [&left, &right].into_iter().enumerate() {
        let text = std::fs::read_to_string(path).map_err(Problem::file(path))?;

        if dataset.destination.is_some() {
            hashes.push(crate::dataset::digest(text.as_bytes()));
        }

        let files = vec![Document { uri: path.to_string_lossy().into_owned(), text }];

        revisions.push(ask(&Request::Build { base: base as u32, files, manifest: None })?);
    }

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
        crate::dataset::compare::save(&dataset, &result, &hashes)?;
    }

    let emit = |writer: &mut dyn Write| -> io::Result<()> {
        serde_json::to_writer(&mut *writer, &result).map_err(io::Error::other)?;

        writeln!(writer)
    };

    if let Some(path) = export {
        publish(&path, |file| emit(file)).map_err(Problem::file(&path))?;
    } else {
        emit(out)?;
    }

    Ok(())
}
