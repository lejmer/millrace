//! Explicit study-root resolution at the host boundary.
use millrace_base::Cancellation;
use millrace_data::Snapshot;
use millrace_import::{Error, Limits, Mapping, load};
use millrace_import_csv::Csv;
use millrace_import_parquet::Parquet;
use std::fs::File;
use std::path::Path;

#[derive(Default)]
pub enum Format {
    #[default]
    Parquet,
    ParquetWindow(millrace_import_parquet::Window),
    Csv(Csv),
}

impl Format {
    /// Resolve within a trusted study directory, then decode a single
    /// immutable capture. Reopening the same name always repins contents.
    pub fn open(
        &self,
        root: &Path,
        path: &Path,
        mapping: &Mapping,
        limits: Limits,
        stop: &dyn Cancellation,
    ) -> Result<Snapshot, Error> {
        stop.check()?;

        if path.is_absolute() {
            return Err(Error::Location);
        }

        let base = root.canonicalize()?;
        let location = base.join(path).canonicalize()?;

        if !location.starts_with(&base) || !location.is_file() {
            return Err(Error::Location);
        }

        let file = File::open(location)?;

        if file.metadata()?.len() > limits.bytes as u64 {
            return Err(Error::Budget);
        }

        load(
            file,
            match self {
                Self::Parquet => &Parquet,
                Self::ParquetWindow(window) => window,
                Self::Csv(csv) => csv,
            },
            mapping,
            limits,
            stop,
        )
    }
}
