//! Cargo owns artifact freshness. The regular CLI owns all Millrace output.
#[path = "../../tools/library/sources.rs"]
mod sources;

use std::path::Path;
use std::process::Command;

pub(super) fn run(root: &Path, release: bool) -> Result<(), String> {
    let dir = Path::new("stdlib").join("std");

    let files = sources::discover(&root.join(&dir)).map_err(|error| error.to_string())?;

    if files.is_empty() {
        return Err("no standard library sources in stdlib/std".into());
    }

    let mut cargo = Command::new(env!("CARGO"));

    cargo.current_dir(root).args(["run", "--locked", "-p", "millrace-cli"]);

    if release {
        cargo.arg("--release");
    }

    let status = cargo
        .args(["--", "check", "--progress", "always", "-v"])
        .args(files.iter().map(|path| dir.join(path)))
        .status()
        .map_err(|e| format!("could not start cargo: {e}"))?;

    if !status.success() {
        return Err(format!("standard library build failed ({status})"));
    }

    Ok(())
}
