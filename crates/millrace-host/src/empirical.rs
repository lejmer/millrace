//! Materialise required observation producers in a private study copy.
//! Preparation either succeeds in full or exposes no partial input set.
mod attachments;
pub mod bundle;

pub(crate) use attachments::attached;

mod forecast;
pub mod inspection;
pub mod objective;
pub mod pricing;
pub mod proxy;

use crate::snapshots::Format;
use millrace_base::Cancellation;
use millrace_data::{Fact, Snapshot, Time};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_import::{Error, Field, Limits, Mapping, Role};
use millrace_model_ir::{
    data::{Provider, Role as Logical, Source},
    study::{Producer, Study},
};
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Type};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

fn field(column: &millrace_model_ir::data::Column) -> Result<Field, Issue> {
    let role = match column.role {
        Logical::Event => Role::Event,
        Logical::Available => Role::Available,
        Logical::Revision => Role::Revision,
        Logical::Sequence => Role::Sequence,
        Logical::Value(id) => {
            let (ty, nullable) = match &column.ty {
                Type::Nullable(t) => (t.as_ref(), true),
                t => (t, false),
            };

            if let Some(encoding) = &column.encoding {
                return Ok(Field {
                    name: column.physical.to_string(),
                    role: Role::Category {
                        id,
                        ty: ty.clone(),
                        encoding: encoding.clone(),
                        nullable,
                    },
                });
            }

            let scale = match ty {
                Type::Bool | Type::Number(Domain::Int, _) => None,
                Type::Number(Domain::Rational, u) => {
                    let scale = u
                        .scale()
                        .filter(|v| (0..=18).contains(v))
                        .ok_or_else(|| Issue::new(column.site, E::LiteralScale))?;

                    Some(scale as u8)
                }
                _ => return Err(Issue::new(column.site, E::Unsupported)),
            };

            Role::Value { id, ty: ty.clone(), scale, nullable }
        }
    };

    Ok(Field { name: column.physical.to_string(), role })
}

pub fn load(root: &Path, source: &Source, stop: &dyn Cancellation) -> Result<Snapshot, Issue> {
    scan(root, source, None, stop)
}

type Interval = std::ops::Range<u64>;

fn scan(root: &Path, source: &Source, events: Option<Interval>, stop: &dyn Cancellation) -> Result<Snapshot, Issue> {
    decode(source, events, |format, mapping, limits| {
        format.open(root, Path::new(&*source.location), mapping, limits, stop)
    })
}

fn decode(
    source: &Source,
    events: Option<Interval>,
    read: impl FnOnce(&Format, &Mapping, Limits) -> Result<Snapshot, Error>,
) -> Result<Snapshot, Issue> {
    let mut limits = Limits::default();

    let format = match source.provider {
        Provider::Parquet => {
            use millrace_symbols::time::Coordinate;

            // Indexed capture bounds retained file storage independently
            // of the file length. Keep the existing decoded row/cell limits.
            limits.bytes = usize::try_from(16_u64 << 30).unwrap_or(usize::MAX);

            let clock = crate::snapshots::utc_clock(Coordinate::seconds(0), source.frequency.grid())
                .map_err(|_| Issue::new(source.site, E::Domain))?;

            Format::Timed(clock.reader(events.map(millrace_import_parquet::Window::new)))
        }
        Provider::Csv => Format::Csv(Default::default()),
    };

    let context = Sha256::new()
        .chain_update(b"millrace.epoch-ticks.tai")
        .chain_update(source.frequency.hz().to_le_bytes())
        .chain_update(source.schema.qualified().as_bytes())
        .finalize();

    let mapping = Mapping {
        source: millrace_data::Source(u64::from_le_bytes(context[..8].try_into().unwrap())),
        context: context.into(),
        fields: source.columns.iter().map(field).collect::<Result<_, _>>()?,
    };

    read(&format, &mapping, limits).map_err(|e| {
        let field = |i: usize, kind| Issue::new(source.columns.get(i).map_or(source.site, |c| c.site), kind);

        match e {
            Error::Field(i) => field(i, E::TypeMismatch),
            Error::Malformed { record, column } => Issue::malformed(source.site, record, column),
            Error::Value { field: i, row } => {
                let site = source.columns.get(i).map_or(source.site, |c| c.site);
                let issue = Issue::observation(site, row);

                if site == source.site {
                    issue
                } else {
                    issue.with_related(source.site)
                }
            }
            Error::Budget | Error::Cancelled => Issue::new(source.site, E::ResourceLimit),
            Error::Location | Error::Io(_) => Issue::source(source.site, E::Inaccessible, source.location.as_ref()),
            _ => Issue::new(source.site, E::Domain),
        }
    })
}

pub fn prepare<'a>(root: &Path, study: &'a Study, stop: &dyn Cancellation) -> Result<Cow<'a, Study>, Issue> {
    resolve(study, |source, events| scan(root, source, events, stop))
}

fn resolve(
    study: &Study,
    mut read: impl FnMut(&Source, Option<Interval>) -> Result<Snapshot, Issue>,
) -> Result<Cow<'_, Study>, Issue> {
    // Pin each source once. One unrestricted query disables pruning for
    // all sibling reads. Each view still enforces its own actual bounds.
    if let Some(site) = study.origins.mismatch(study) {
        return Err(Issue::new(site, E::InputChanged));
    }

    let mut windows = BTreeMap::<SourceSpan, Option<Interval>>::new();

    for (producer, _) in study.producers.values() {
        let Producer::Observation { query, .. } = producer else {
            continue;
        };

        if let Some(partition) = &query.partition
            && (partition.source != query.source || partition.start >= partition.end)
        {
            return Err(Issue::new(partition.site, E::Domain).with_related(query.source.site));
        }

        let range = query.partition.as_ref().map(|p| p.start..p.end);

        windows
            .entry(query.source.site)
            .and_modify(|prior| {
                *prior = match (prior.as_ref(), range.as_ref()) {
                    (Some(a), Some(b)) => Some(a.start.min(b.start)..a.end.max(b.end)),
                    _ => None,
                };
            })
            .or_insert(range);
    }

    if windows.is_empty() {
        return Ok(Cow::Borrowed(study));
    }

    let mut resolved = study.clone();
    let mut snapshots = BTreeMap::new();

    for (producer, site) in resolved.producers.values_mut() {
        let Producer::Observation { query, evidence } = producer else {
            continue;
        };

        let source = &query.source;

        let snapshot = match snapshots.entry(source.site) {
            std::collections::btree_map::Entry::Occupied(e) => {
                let (origin, snapshot) = e.into_mut();

                if origin != source {
                    return Err(Issue::new(*site, E::Domain).with_related(source.site));
                }

                snapshot
            }
            std::collections::btree_map::Entry::Vacant(e) => {
                &mut e
                    .insert((source.clone(), read(source, windows.remove(&source.site).flatten())?))
                    .1
            }
        };

        *evidence = Some(millrace::observations::evaluate(query, snapshot, *site)?.into());
    }

    Ok(Cow::Owned(resolved))
}

/// A single, immutable training vintage. Opening another column, evaluating
/// a different objective or changing solver settings never reopens the file.
pub struct Training<'a> {
    partition: &'a millrace_model_ir::data::Partition,
    snapshot: Snapshot,
    sample: millrace::estimation::Sample,
}

impl<'a> Training<'a> {
    pub fn open(
        root: &Path,
        study: &'a Study,
        sample: &str,
        name: &str,
        known_at: Time,
        stop: &dyn Cancellation,
    ) -> Result<Self, Issue> {
        use millrace_model_ir::data::Purpose;

        let partition = study
            .samples
            .get(sample)
            .and_then(|group| group.get(name))
            .ok_or_else(|| Issue::new(study.site, E::Missing))?;

        if partition.purpose != Purpose::Training {
            return Err(Issue::new(partition.site, E::Domain));
        }

        let policy = Sha256::new()
            .chain_update(b"millrace.training.immediate-delivery.epoch-seconds.1")
            .chain_update(sample.as_bytes())
            .chain_update([0])
            .chain_update(name.as_bytes())
            .finalize()
            .into();

        // A later forecast may score other declared partitions of this
        // sample. Capture their enclosing window in the same transaction.
        let range = study.samples[sample]
            .values()
            .filter(|p| p.source.site == partition.source.site)
            .fold(partition.start..partition.end, |r, p| r.start.min(p.start)..r.end.max(p.end));

        Ok(Self {
            partition,
            snapshot: scan(root, &partition.source, Some(range), stop)?,
            sample: millrace::estimation::Sample {
                entity: 0,
                window: partition.start..partition.end,
                known_at,
                purpose: partition.purpose,
                policy,
                tick_seconds: partition.source.frequency.grid().step(),
            },
        })
    }

    fn check_libraries(
        &self,
        workspace: &millrace_frontend::Workspace,
        libraries: &[&str],
        stop: &dyn Cancellation,
    ) -> Result<(), Issue> {
        let issue = |kind| Issue::new(self.partition.site, kind);
        let invalid = || issue(E::TypeMismatch);

        // A local replacement under the same module name may rearrange
        // fields of identical type. Only decode the shipped record layout.
        let index = workspace.index(stop).map_err(|_| issue(E::ResourceLimit))?;

        for library in libraries {
            let tree = index.tree(library).ok_or_else(invalid)?;

            if !workspace.is_embedded(tree.source().revision().file) {
                return Err(invalid());
            }
        }

        Ok(())
    }

    pub fn surface(
        &self,
        market: millrace::calibration::Market,
        fields: millrace::calibration::Columns<&str>,
        stop: &dyn Cancellation,
    ) -> Result<millrace::calibration::Surface, Issue> {
        self.market_surface(market, fields, None, stop)
    }

    fn market_surface(
        &self,
        market: millrace::calibration::Market,
        fields: millrace::calibration::Columns<&str>,
        curve: Option<std::sync::Arc<millrace::calibration::Curve>>,
        stop: &dyn Cancellation,
    ) -> Result<millrace::calibration::Surface, Issue> {
        use millrace::calibration::{Columns, Surface};

        let columns = Columns {
            strike: self.column(fields.strike)?.0,
            call: self.column(fields.call)?.0,
            expiry: self.column(fields.expiry)?.0,
            bid: self.column(fields.bid)?.0,
            ask: self.column(fields.ask)?.0,
        };

        self.project(fields.strike, |input| {
            Surface::project(
                input,
                self.sample.clone(),
                columns,
                (market, curve),
                Limits::default().rows,
                stop,
            )
        })
    }

    fn column(&self, column: &str) -> Result<(millrace_core::ColumnId, SourceSpan), Issue> {
        let field = self
            .partition
            .source
            .columns
            .iter()
            .find(|c| c.name.as_ref() == column)
            .ok_or_else(|| Issue::new(self.partition.site, E::Missing))?;

        let Logical::Value(id) = field.role else {
            return Err(Issue::new(field.site, E::TypeMismatch));
        };

        Ok((id, field.site))
    }

    pub fn members(&self) -> Result<impl Iterator<Item = Fact> + '_, Issue> {
        self.sample
            .observations(&self.snapshot, &|_, f: Fact| Some(f.available))
            .map(|rows| rows.map(|row| row.fact()))
            .map_err(|_| Issue::new(self.partition.site, E::Domain))
    }

    fn project<T>(
        &self,
        column: &str,
        run: impl FnOnce(&mut millrace::estimation::Projection<'_>) -> Result<T, millrace::estimation::Error>,
    ) -> Result<T, Issue> {
        use millrace::estimation::{Error, Projection};

        let (id, site) = self.column(column)?;

        Projection::checked(
            &self.snapshot,
            &|_, f: Fact| Some(f.available),
            id,
            &self.partition.source,
            Limits::default().cells * 16,
            run,
        )
        .map_err(|error| {
            let kind = match error {
                Error::Contract(issue) => return issue.with_related(self.partition.site),
                Error::Limit | Error::Cancelled => E::ResourceLimit,
                Error::NonNumeric(_) | Error::Alignment => E::TypeMismatch,
                Error::Protected => E::Contract,
                _ => E::Domain,
            };

            Issue::new(site, kind).with_related(self.partition.site)
        })
    }

    pub fn series(&self, column: &str, stop: &dyn Cancellation) -> Result<millrace::estimation::Series, Issue> {
        self.project(column, |input| self.sample.project(input, Limits::default().rows, stop))
    }
}
