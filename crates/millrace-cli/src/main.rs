//! Headless compiler entry point.
mod command;
mod driver;
mod report;
mod run;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = command::Cli::parse();
    let renderer = report::Renderer::new(&args);
    let mut workspace = millrace_frontend::Workspace::default();
    let mut out = std::io::stdout().lock();
    match driver::execute(&mut workspace, args.command, &mut out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            if let Err(e) = renderer.emit(&workspace, &problem) {
                eprintln!("{e}");
            }
            ExitCode::FAILURE
        }
    }
}
