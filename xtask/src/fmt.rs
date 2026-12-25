use std::path::Path;
use std::process::Command;

pub(super) fn run(root: &Path, check: bool) -> Result<(), String> {
    let mut command = Command::new(env!("CARGO"));

    command.current_dir(root).args(["fmt", "--all"]);

    if check {
        command.arg("--check");
    }

    let status = command
        .status()
        .map_err(|error| format!("could not start cargo fmt: {error}"))?;

    if !status.success() {
        return Err(format!(
            "cargo fmt failed ({status}). Run `cargo xtask fmt` to apply formatting."
        ));
    }

    // Structural boundaries depend on the layout chosen by rustfmt.
    if check {
        rust_style::check_formatting(root)
    } else {
        rust_style::format_workspace(root)
    }
}
