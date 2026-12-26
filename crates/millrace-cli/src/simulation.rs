//! Read-only views of a committed run. No replay or re-evaluation for display.
mod human;
mod machine;

use crate::{
    command::{OutputFormat, Presentation},
    report::Renderer,
};
use millrace::dynamics::{Run, Time};
use std::{
    io::{self, Write},
    path::Path,
};

pub struct Report<'a> {
    pub module: &'a str,
    pub dataset: Option<&'a Path>,
    pub manifest: &'a Path,
    pub through: u64,
    pub paused: bool,
    pub restored: Option<(&'a Path, u64, Option<Time>)>,
    pub saved: Option<&'a Path>,
    pub units: &'a [String],
    pub scales: &'a [Option<u8>],
    pub run: &'a Run<'a>,
}

impl Report<'_> {
    pub fn write(&self, out: &mut impl Write, settings: &Presentation, renderer: &Renderer) -> io::Result<()> {
        match settings.format {
            OutputFormat::Human => human::write(out, self, settings, renderer),
            OutputFormat::Json | OutputFormat::Jsonl => {
                machine::write(out, self, settings.format == OutputFormat::Jsonl)
            }
        }
    }
}
