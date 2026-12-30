//! Package for the current host. The extension never searches PATH for a server.
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(clap::Args)]
pub struct Options {
    /// Produce a VSIX without installing it.
    #[arg(long, conflicts_with_all = ["test", "test_protocol"])]
    package_only: bool,

    /// Install into a clean test profile and exercise the packaged extension.
    #[arg(long)]
    test: bool,

    /// Verify the installed server against the CLI without opening an editor window.
    #[arg(long, conflicts_with = "test")]
    test_protocol: bool,

    /// VS Code CLI executable, e.g. code-insiders.
    #[arg(long, default_value = if cfg!(windows) { "code.cmd" } else { "code" })]
    code: PathBuf,
}

fn platform() -> Result<String, String> {
    let os = match std::env::consts::OS {
        "windows" => "win32",
        "linux" if cfg!(target_env = "musl") => "alpine",
        "linux" => "linux",
        "macos" => "darwin",
        other => return Err(format!("Unsupported VS Code platform {other}")),
    };

    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => return Err(format!("Unsupported VS Code architecture {other}")),
    };

    Ok(format!("{os}-{arch}"))
}

fn step(label: &str, command: &mut Command) -> Result<(), String> {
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

pub fn run(root: &Path, options: Options) -> Result<(), String> {
    let platform = platform()?;
    let target = root.join("target");
    let client = root.join("clients/vscode");
    let dist = client.join("dist");
    let server = format!("millrace-lsp{}", std::env::consts::EXE_SUFFIX);
    let vsix = target.join(format!("millrace-{platform}.vsix"));

    let npm = || {
        let mut command = Command::new(if cfg!(windows) {
            "npm.cmd"
        } else {
            "npm"
        });

        command.current_dir(&client);

        command
    };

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

    if options.test || options.test_protocol {
        cargo.args(["-p", "millrace-cli"]);
    }

    step("Building the language server", &mut cargo)?;

    step(
        "Installing locked client dependencies",
        npm().args(["ci", "--ignore-scripts", "--no-audit", "--no-fund"]),
    )?;

    step("Building the VS Code client", npm().args(["run", "build"]))?;

    std::fs::copy(target.join("release").join(&server), dist.join(&server))
        .map_err(|e| format!("Could not stage {server}: {e}"))?;

    step(
        "Packaging the extension",
        npm().args(["run", "package", "--", "--target", &platform, "--out"]).arg(&vsix),
    )?;

    eprintln!("Built {}", vsix.display());

    if options.package_only {
        return Ok(());
    }

    if options.test || options.test_protocol {
        return test(&options.code, &client, &vsix, &target, options.test);
    }

    step(
        "Installing Millrace in VS Code",
        Command::new(options.code).arg("--install-extension").arg(vsix).arg("--force"),
    )?;

    eprintln!("Reload any open VS Code windows to use the new extension.");

    Ok(())
}

fn test(code: &Path, client: &Path, vsix: &Path, target: &Path, editor: bool) -> Result<(), String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;

    let dir = target.join(format!("vscode-test-{}-{}", std::process::id(), stamp.as_nanos()));
    let folder = dir.join("workspace");
    let tests = client.join("test");

    std::fs::create_dir(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    std::fs::create_dir(&folder).map_err(|e| e.to_string())?;

    let isolated = || {
        let mut command = Command::new(code);

        command
            .arg("--user-data-dir")
            .arg(dir.join("profile"))
            .arg("--extensions-dir")
            .arg(dir.join("extensions"));

        command
    };

    step(
        "Installing in an isolated profile",
        isolated().arg("--install-extension").arg(vsix),
    )?;

    let dist = std::fs::read_dir(dir.join("extensions"))
        .map_err(|e| e.to_string())?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with("lejmer.millrace-"))
        .ok_or("VS Code did not install Millrace")?
        .path()
        .join("dist");

    let suffix = std::env::consts::EXE_SUFFIX;

    step(
        "Checking the installed server against the CLI",
        Command::new("node")
            .current_dir(target.parent().unwrap())
            .arg(tests.join("protocol.cjs"))
            .arg(dist.join(format!("millrace-lsp{suffix}")))
            .arg(target.join("release").join(format!("millrace{suffix}"))),
    )?;

    if editor {
        step(
            "Testing the installed extension",
            isolated()
                .args([
                    "--new-window",
                    "--wait",
                    "--skip-welcome",
                    "--skip-release-notes",
                    "--disable-workspace-trust",
                ])
                .arg(format!("--extensionDevelopmentPath={}", tests.join("host").display()))
                .arg(format!("--extensionTestsPath={}", tests.join("suite.cjs").display()))
                .arg(&folder),
        )?;

        if !dir.join("passed").is_file() {
            return Err(format!("The extension host did not finish. Inspect {}", dir.display()));
        }
    }

    // Only the fresh isolated profile created by this invocation.
    if let Err(error) = std::fs::remove_dir_all(&dir) {
        eprintln!("Could not clean {}: {error}", dir.display());
    }

    Ok(())
}
