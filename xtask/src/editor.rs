//! Both editor packages carry the locked release server for the build host.
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn step(label: &str, command: &mut Command) -> Result<(), String> {
    eprintln!("{label}");

    let status = command.status().map_err(|error| {
        format!(
            "Could not launch {} for {label}: {error}",
            command.get_program().to_string_lossy()
        )
    })?;

    if !status.success() {
        return Err(format!("{label} failed ({status})"));
    }

    Ok(())
}

pub(super) fn build(root: &Path, with_cli: bool) -> Result<PathBuf, String> {
    let target = root.join("target");
    let mut cargo = Command::new(env!("CARGO"));

    cargo
        .current_dir(root)
        .args([
            "build",
            "--release",
            "--locked",
            "-p",
            "millrace-lsp",
            "--target-dir",
        ])
        .arg(&target);

    if with_cli {
        cargo.args(["-p", "millrace-cli"]);
    }

    step("Building the language server", &mut cargo)?;

    Ok(target
        .join("release")
        .join(format!("millrace-lsp{}", std::env::consts::EXE_SUFFIX)))
}

pub(super) fn test_server(root: &Path, binary: &Path) -> Result<(), String> {
    let python = if cfg!(windows) {
        "python"
    } else {
        "python3"
    };

    step(
        "Running the shared editor transcript",
        Command::new(python)
            .current_dir(root)
            .args(["-B", "crates/millrace-lsp/tests/editor.py"])
            .arg(binary),
    )
}
