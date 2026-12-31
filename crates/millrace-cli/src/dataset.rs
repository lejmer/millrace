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
use std::{cell::OnceCell, path::PathBuf, rc::Rc};

/// A report can outlive the options moved into a study. Only expose the
/// destination after the exporter has committed its manifest.
#[derive(Clone, Default)]
pub struct Receipt(Rc<OnceCell<PathBuf>>);

impl Receipt {
    pub fn path(&self) -> Option<&std::path::Path> {
        self.0.get().map(PathBuf::as_path)
    }
}

#[derive(Clone, Copy, Default, ValueEnum)]
enum Format {
    #[default]
    Parquet,
    Csv,
}

#[derive(Args)]
pub struct Options {
    /// Write tables to a new directory. Relative paths start in the working directory.
    #[arg(
        help_heading = "Save tables",
        long = "output",
        short = 'o',
        value_name = "DIR",
        value_parser = crate::command::output_path(),
    )]
    pub destination: Option<PathBuf>,
    #[arg(skip)]
    receipt: OnceCell<Receipt>,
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
        default_value_t = std::num::NonZeroUsize::new(Selection::default().rows).unwrap(),
        requires = "destination",
    )]
    batch_rows: std::num::NonZeroUsize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            destination: None,
            receipt: OnceCell::new(),
            output_format: Format::default(),
            tables: vec![],
            columns: vec![],
            batch_rows: std::num::NonZeroUsize::new(Selection::default().rows).unwrap(),
        }
    }
}

impl Options {
    /// Subscribe only for human reports with a requested export.
    pub fn receipt(&self) -> Option<Receipt> {
        self.destination.as_ref()?;

        Some(self.receipt.get_or_init(Receipt::default).clone())
    }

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
            rows: self.batch_rows.get(),
        };

        Publication::create(path, encoding, schemas, &selection)
            .map(Some)
            .map_err(Problem::file(path))
    }

    pub fn finish(&self, output: Publication, command: &str, status: &str, mut metadata: Value) -> Result<()> {
        let path = self.destination.as_ref().unwrap();

        metadata["batch_rows"] = json!(self.batch_rows);
        output.finish(command, status, metadata).map_err(Problem::file(path))?;

        if let Some(receipt) = self.receipt.get() {
            receipt.0.get_or_init(|| path.clone());
        }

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
