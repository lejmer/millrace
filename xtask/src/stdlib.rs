//! Cargo owns artifact freshness. The regular CLI owns all Millrace output.
use std::path::Path;
use std::process::Command;

pub(super) fn run(root: &Path, release: bool) -> Result<(), String> {
    let dir = Path::new("stdlib").join("std");

    let mut files = std::fs::read_dir(root.join(&dir))
        .map_err(|error| error.to_string())?
        .map(|entry| entry.map(|file| dir.join(file.file_name())))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;

    files.retain(|p| p.extension().is_some_and(|ext| ext == "mr"));
    files.sort();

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
        .args(files)
        .status()
        .map_err(|e| format!("could not start cargo: {e}"))?;

    if !status.success() {
        return Err(format!("standard library build failed ({status})"));
    }

    Ok(())
}
