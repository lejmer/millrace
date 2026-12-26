//! Project selected result columns once, then stream bounded batches.
mod publication;
mod selection;

pub use publication::{Encoding, Output, Publication};

use millrace_results::{Batch, Cell, Schema};
pub use selection::Selection;
use serde::Serialize;
use std::io;

pub const VERSION: u16 = 1;

#[derive(Debug, Serialize)]
pub struct Manifest {
    pub version: u16,
    pub millrace: &'static str,
    pub edition: u16,
    pub command: String,
    pub format: String,
    pub status: String,
    pub metadata: serde_json::Value,
    pub tables: Vec<Table>,
}

#[derive(Debug, Serialize)]
pub struct Table {
    #[serde(flatten)]
    pub schema: Schema,
    pub rows: u64,
    #[serde(flatten)]
    pub storage: Storage,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Storage {
    Single(Receipt),
    Partitioned {
        parts: Vec<Part>,
    },
}

impl Storage {
    pub fn files(&self) -> impl Iterator<Item = &Receipt> {
        let (first, rest) = match self {
            Self::Single(file) => (Some(file), &[][..]),
            Self::Partitioned { parts } => (None, parts.as_slice()),
        };

        first.into_iter().chain(rest.iter().map(|p| &p.receipt))
    }
}

#[derive(Debug, Serialize)]
pub struct Part {
    pub rows: u64,
    #[serde(flatten)]
    pub receipt: Receipt,
}

/// A factory creates an independent sink for each selected table.
/// Empty tables receive the schema and a finish call.
pub trait Factory {
    fn batches_per_file(&self) -> usize {
        usize::MAX
    }

    fn open(&self, schema: &Schema, part: usize) -> io::Result<Box<dyn Writer>>;
}

pub trait Writer {
    fn write(&mut self, batch: &Batch) -> io::Result<()>;

    fn finish(self: Box<Self>) -> io::Result<Receipt>;
}

#[derive(Debug, Serialize)]
pub struct Receipt {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

pub struct Dataset {
    tables: Vec<Option<Stream>>,
    factory: Box<dyn Factory>,
    limit: usize,
    poisoned: bool,
}

struct Stream {
    writer: Box<dyn Writer>,
    batch: Batch,
    schema: Schema,
    rows: u64,
    parts: Vec<Part>,
    batches: usize,
}

impl Stream {
    fn flush(&mut self, factory: &dyn Factory) -> io::Result<()> {
        if self.batch.rows() > 0 {
            if self.batches == factory.batches_per_file() {
                let next = factory.open(&self.schema, self.parts.len() + 1)?;
                let receipt = std::mem::replace(&mut self.writer, next).finish()?;

                self.parts.push(Part { receipt, rows: self.rows });
                self.rows = 0;
                self.batches = 0;
            }

            self.writer.write(&self.batch)?;
            self.batches += 1;
            self.rows += self.batch.rows() as u64;
            self.batch.clear();
        }

        Ok(())
    }
}

impl millrace_results::Sink for Dataset {
    fn selected(&self, table: usize) -> bool {
        self.selected(table)
    }

    fn push(&mut self, table: usize, row: &[Cell<'_>]) -> io::Result<()> {
        self.push(table, row)
    }
}

impl Dataset {
    pub fn open(schemas: Vec<Schema>, selection: &Selection, factory: Box<dyn Factory>) -> io::Result<Self> {
        if factory.batches_per_file() == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let projected = selection.resolve(&schemas)?;
        let mut tables = Vec::with_capacity(schemas.len());

        for (mut schema, fields) in schemas.into_iter().zip(projected) {
            let Some(fields) = fields else {
                tables.push(None);
                continue;
            };

            let batch = Batch::project(&schema.columns, |f| fields.contains(f.name));

            schema.columns.retain(|f| fields.contains(f.name));

            let writer = factory.open(&schema, 0)?;

            tables.push(Some(Stream {
                writer,
                batch,
                schema,
                rows: 0,
                parts: Vec::new(),
                batches: 0,
            }));
        }

        Ok(Self {
            tables,
            factory,
            limit: selection.rows,
            poisoned: false,
        })
    }

    pub fn selected(&self, table: usize) -> bool {
        self.tables.get(table).is_some_and(Option::is_some)
    }

    pub fn push(&mut self, table: usize, row: &[Cell<'_>]) -> io::Result<()> {
        if self.poisoned {
            return Err(io::ErrorKind::BrokenPipe.into());
        }

        self.poisoned = true;

        if let Some(stream) = self.tables.get_mut(table).ok_or(io::ErrorKind::InvalidInput)? {
            stream.batch.push(row)?;

            if stream.batch.rows() >= self.limit || stream.batch.bytes() >= 2 * 1024 * 1024 {
                stream.flush(&*self.factory)?;
            }
        }

        self.poisoned = false;

        Ok(())
    }

    pub fn finish(self) -> io::Result<Vec<Table>> {
        if self.poisoned {
            return Err(io::ErrorKind::BrokenPipe.into());
        }

        let mut out = vec![];

        for mut s in self.tables.into_iter().flatten() {
            s.flush(&*self.factory)?;

            let receipt = s.writer.finish()?;

            let rows = s.parts.iter().map(|p| p.rows).sum::<u64>() + s.rows;

            let storage = if s.parts.is_empty() {
                Storage::Single(receipt)
            } else {
                s.parts.push(Part { receipt, rows: s.rows });

                Storage::Partitioned { parts: s.parts }
            };

            out.push(Table { schema: s.schema, rows, storage });
        }

        Ok(out)
    }
}
