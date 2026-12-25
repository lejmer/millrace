//! Headless compiler entry point.
mod command;
mod driver;
mod input;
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
        Ok(reports) => {
            if !reports.is_empty()
                && let Err(e) = renderer.emit(&workspace, &driver::Problem::Reports(reports))
            {
                eprintln!("{e}");

                return ExitCode::FAILURE;
            }

            ExitCode::SUCCESS
        }
        Err(problem) => {
            if let Err(e) = renderer.emit(&workspace, &problem) {
                eprintln!("{e}");
            }

            ExitCode::FAILURE
        }
    }
}

mod study;
