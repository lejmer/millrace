//! Build against a local IntelliJ Platform SDK. No IDE download or plugin
//! repository access is required, including for the installed editor tests.
mod ide;
mod package;
mod test;

use crate::editor;
use ide::Ide;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(clap::Args)]
pub struct Options {
    /// Product name or installation directory. Defaults to MILLRACE_IDE, then PyCharm or RustRover.
    #[arg(long)]
    ide: Option<PathBuf>,

    /// Path to a Kotlin compiler distribution. Defaults to KOTLIN_HOME or target/tools/kotlinc.
    #[arg(long)]
    kotlin_home: Option<PathBuf>,

    /// Install into a custom plugins directory.
    #[arg(long, conflicts_with_all=["package_only", "test", "test_protocol"])]
    plugins_dir: Option<PathBuf>,

    /// Build a host-specific installable ZIP only.
    #[arg(long, alias = "package", conflicts_with_all = ["test", "test_protocol"])]
    package_only: bool,

    /// Run the shared transcript and a headless IDE in an isolated profile.
    #[arg(long)]
    test: bool,

    /// Test the packaged server without starting the IDE.
    #[arg(long, conflicts_with = "test")]
    test_protocol: bool,
}

pub fn run(root: &Path, options: Options) -> Result<()> {
    let ide = Ide::find(options.ide)?;
    let target = root.join("target");

    let kotlin = options
        .kotlin_home
        .or_else(|| std::env::var_os("KOTLIN_HOME").map(PathBuf::from))
        .unwrap_or_else(|| target.join("tools/kotlinc"));

    let compiler = kotlin.join("lib/kotlin-compiler.jar");

    if !compiler.is_file() {
        return Err(format!(
            "Missing {}. Extract the Kotlin compiler or set KOTLIN_HOME. See docs/contributing/xtask.md.",
            compiler.display()
        )
        .into());
    }

    let binary = editor::build(root, false)?;
    let staging = tempfile::Builder::new().prefix("millrace-jetbrains-").tempdir_in(&target)?;

    let build = package::Build {
        root,
        ide: &ide,
        temp: staging.path(),
        compiler: &compiler,
    };

    let archive = build.bundle(&binary)?;

    eprintln!("Built {}", archive.display());

    if options.package_only {
        return Ok(());
    }

    if options.test || options.test_protocol {
        let plugins = staging.path().join("plugins");
        let installed = package::install(&archive, &plugins)?;

        editor::test_server(root, &installed.join("bin").join(binary.file_name().unwrap()))?;

        if options.test {
            build.test_plugin(&plugins, &installed)?;

            if let Err(error) = test::launch(&ide, root, staging.path()) {
                return Err(format!("{error}\nSee {}", staging.keep().display()).into());
            }
        }

        return Ok(());
    }

    let plugins = match options.plugins_dir {
        Some(dir) => dir,
        None => ide.plugins()?,
    };

    let installed = package::install(&archive, &plugins)?;

    eprintln!("Installed {}. Restart the IDE to load Millrace.", installed.display());

    Ok(())
}
