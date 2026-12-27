//! Explicit dataset output is orthogonal to the terminal and JSON protocols.
pub mod check;
pub mod compare;
pub mod research;

use crate::driver::{Problem, Result};
use clap::{Args, ValueEnum};
use millrace_export::{Encoding, Publication, Selection};
use millrace_frontend::Workspace;
use millrace_results::Schema;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[derive(Clone, Copy, Default, ValueEnum)]
enum Format {
    #[default]
    Parquet,
    Csv,
}

#[derive(Args)]
pub struct Options {
    /// Write analytical tables to a new directory.
    #[arg(help_heading = "Save tables", long = "output", short = 'o', value_name = "DIR")]
    pub destination: Option<PathBuf>,
    /// Physical encoding for all selected tables.
    #[arg(
        help_heading = "Save tables",
        long,
        value_enum,
        default_value_t = Format::Parquet,
        requires = "destination",
    )]
    output_format: Format,
    /// Comma-separated tables. Required reference tables are included.
    #[arg(help_heading = "Save tables", long, value_delimiter = ',', requires = "destination")]
    pub tables: Vec<String>,
    /// Keep selected table.column pairs and keys. Other tables retain all fields.
    #[arg(help_heading = "Save tables", long, value_delimiter = ',', requires = "destination")]
    columns: Vec<String>,
    /// Maximum rows per batch or Parquet row group.
    #[arg(
        help_heading = "Save tables",
        long,
        default_value_t = Selection::default().rows as u32,
        requires = "destination",
        value_parser = clap::value_parser!(u32).range(1..=1048576),
    )]
    batch_rows: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            destination: None,
            output_format: Format::default(),
            tables: vec![],
            columns: vec![],
            batch_rows: Selection::default().rows as u32,
        }
    }
}

impl Options {
    pub fn open(&self, schemas: Vec<Schema>, defaults: Vec<String>) -> Result<Option<Publication>> {
        let Some(path) = &self.destination else {
            return Ok(None);
        };

        let encoding: Box<dyn Encoding> = match self.output_format {
            Format::Csv => Box::new(millrace_export_csv::Csv),
            Format::Parquet => Box::new(millrace_export_parquet::Parquet),
        };

        let selection = Selection {
            tables: if self.tables.is_empty() {
                defaults
            } else {
                self.tables.clone()
            },
            columns: self.columns.clone(),
            rows: self.batch_rows as usize,
        };

        Publication::create(path, encoding, schemas, &selection)
            .map(Some)
            .map_err(Problem::file(path))
    }

    pub fn finish(&self, output: Publication, command: &str, status: &str, mut metadata: Value) -> Result<()> {
        let path = self.destination.as_ref().unwrap();

        metadata["batch_rows"] = json!(self.batch_rows);
        output.finish(command, status, metadata).map_err(Problem::file(path))?;

        Ok(())
    }
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn sources(w: &Workspace) -> Value {
    Value::Array(
        w.files()
            .map(|(id, file)| json!({"file":id,"sha256":digest(file.text().as_bytes())}))
            .collect(),
    )
}
