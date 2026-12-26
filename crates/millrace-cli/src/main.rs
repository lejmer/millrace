//! Headless compiler entry point.
mod command;
mod driver;
mod input;
mod presentation;
mod report;
mod run;
mod study;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = command::Cli::parse();
    let renderer = report::Renderer::new(&args);
    let mut workspace = millrace_frontend::Workspace::default();
    let mut stdout = std::io::stdout().lock();

    let result = if let command::Command::Study { presentation, .. } = &args.command {
        let mode = if presentation.format == command::OutputFormat::Human {
            presentation::choice(args.color)
        } else {
            anstream::ColorChoice::AlwaysAnsi
        };

        let mut out = std::io::BufWriter::new(anstream::AutoStream::new(stdout, mode));

        driver::execute(&mut workspace, args.command, &mut out, &renderer)
    } else {
        driver::execute(&mut workspace, args.command, &mut stdout, &renderer)
    };

    match result {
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
