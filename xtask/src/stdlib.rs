//! Cargo owns artifact freshness. The regular CLI owns all Millrace output.
use crate::sources;
use std::path::Path;
use std::process::Command;

pub(super) fn run(root: &Path, release: bool, cli: Option<&Path>) -> Result<(), String> {
    let dir = Path::new("stdlib").join("std");

    let files = sources::discover(&root.join(&dir)).map_err(|error| error.to_string())?;

    if files.is_empty() {
        return Err("no standard library sources in stdlib/std".into());
    }

    let mut command = if let Some(path) = cli {
        Command::new(path.canonicalize().map_err(|error| format!("{}: {error}", path.display()))?)
    } else {
        let mut cargo = Command::new(env!("CARGO"));

        cargo.args(["run", "--locked", "-p", "millrace-cli"]);

        if release {
            cargo.arg("--release");
        }

        cargo.arg("--");

        cargo
    };

    let status = command
        .current_dir(root)
        .args(["check", "--progress", "always", "-v"])
        .args(files.iter().map(|path| dir.join(path)))
        .status()
        .map_err(|e| format!("could not start standard library check: {e}"))?;

    if !status.success() {
        return Err(format!("standard library build failed ({status})"));
    }

    Ok(())
}
