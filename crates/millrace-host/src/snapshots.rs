//! Explicit study-root resolution at the host boundary.
use millrace_base::Cancellation;
use millrace_data::Snapshot;
use millrace_import::{Error, Limits, Mapping, load};
use millrace_import_csv::Csv;
use millrace_import_parquet::{Clock, Parquet};
use millrace_symbols::time::{Coordinate, Grid};
use std::fs::File;
use std::path::Path;

#[derive(Default)]
pub enum Format {
    #[default]
    Parquet,
    Timed(millrace_import_parquet::Timed),
    Csv(Csv),
}

pub(crate) fn resolve(root: &Path, path: &Path) -> Result<File, Error> {
    if path.is_absolute() {
        return Err(Error::Location);
    }

    let base = root.canonicalize()?;
    let location = base.join(path).canonicalize()?;

    if !location.starts_with(&base) || !location.is_file() {
        return Err(Error::Location);
    }

    Ok(File::open(location)?)
}

impl Format {
    pub(crate) fn reader(&self) -> &dyn millrace_import::Reader {
        match self {
            Self::Parquet => &Parquet,
            Self::Timed(reader) => reader,
            Self::Csv(csv) => csv,
        }
    }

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

        let file = resolve(root, path)?;
        let length = file.metadata()?.len();

        if length > limits.bytes as u64 {
            return Err(Error::Budget);
        }

        let reader = self.reader();

        if length > 8 << 20 {
            millrace_import::load_indexed(file, reader, mapping, limits, stop)
        } else {
            load(file, reader, mapping, limits, stop)
        }
    }
}

struct Rules {
    range: std::ops::Range<i64>,
    base: i64,
    changes: Vec<i64>,
}

fn calendar() -> Option<Rules> {
    use millrace::Data;
    use millrace_numerics::Number;
    use millrace_symbols::known::providers;

    let workspace = millrace_frontend::Workspace::standard();

    let Data::Record(fields) = workspace.evaluate(providers::UTC_RULES, "utc_rules").ok()? else {
        return None;
    };

    let [
        first,
        end,
        Data::Num(Number::Int(base)),
        Data::List(changes),
    ] = fields.as_ref()
    else {
        return None;
    };

    let midnight = |v: &Data| {
        let Data::Num(Number::Int(day)) = v else {
            return None;
        };

        day.checked_mul(86400)
    };

    Some(Rules {
        range: midnight(first)?..midnight(end)?,
        base: *base,
        changes: changes.iter().map(midnight).collect::<Option<_>>()?,
    })
}

/// Pin exactly the same leap dates used by std.time.civil. No system time zone
/// or platform timestamp conversion participates in preparation.
pub fn utc_clock(origin: Coordinate, grid: Grid) -> Result<Clock, Error> {
    static RULES: std::sync::OnceLock<Option<Rules>> = std::sync::OnceLock::new();

    let rules = RULES.get_or_init(calendar).as_ref().ok_or(Error::Schema)?;

    Clock::new(origin, grid, rules.range.clone(), rules.base, rules.changes.clone())
}
