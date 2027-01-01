//! Repository maintenance tasks.

mod editor;
mod fmt;
mod jetbrains;
#[path = "../../tools/library/sources.rs"]
mod sources;
mod stdlib;
mod vscode;

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "cargo xtask", bin_name = "cargo xtask", about = "Millrace repository tasks")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Bundle and install Millrace for a local JetBrains IDE.
    Jetbrains(jetbrains::Options),
    /// Build and install the VS Code extension with its release language server.
    Vscode(vscode::Options),
    /// Build the bundled standard library and check its sources with Millrace.
    Stdlib {
        /// Build the optimised toolchain.
        #[arg(long)]
        release: bool,
        /// Check sources with this prebuilt CLI, without invoking Cargo.
        #[arg(long, conflicts_with = "release")]
        cli: Option<PathBuf>,
    },
    /// Format all Rust sources with rustfmt and the workspace spacing rules.
    Fmt {
        /// Report formatting differences without writing any files.
        #[arg(long)]
        check: bool,
    },
}

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is a direct child of the workspace root");

    let result = match Cli::parse().task {
        Task::Jetbrains(options) => jetbrains::run(root, options).map_err(|error| error.to_string()),
        Task::Vscode(options) => vscode::run(root, options),
        Task::Stdlib { release, cli } => stdlib::run(root, release, cli.as_deref()),
        Task::Fmt { check } => fmt::run(root, check),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");

            ExitCode::FAILURE
        }
    }
}
