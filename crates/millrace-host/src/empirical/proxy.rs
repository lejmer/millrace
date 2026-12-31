//! Bridge the fixed-horizon research job to shared observation readers.
//! Only the scoring procedure may use these outcomes. Discovery still
//! evaluates the declared mechanism without empirical inputs.
use super::{E, Error, Fact, Field, Format, Issue, Limits, Mapping, Path, Role, Sha256, Time, Type};
use millrace::empirical::{Dataset, Observation};
use millrace_base::Cancellation;
use millrace_core::ColumnId;
use millrace_data::{Namespace, Registry, Source};
use millrace_import::Crosswalk;
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Encoding, ScalarValue};
use sha2::Digest;

const VALUE: ColumnId = ColumnId(0);

/// Input requires one feature and one label series, each in event and
/// revision order. A null is a recorded absence. A missing row is distinct.
pub fn attach(
    dataset: &mut Dataset,
    path: &Path,
    site: SourceSpan,
    stop: &dyn Cancellation,
) -> Result<[u8; 32], Issue> {
    let invalid = |kind| Issue::new(site, kind);

    if !dataset.features.is_empty() || !dataset.labels.is_empty() {
        return Err(invalid(E::Duplicate));
    }

    let file = path.file_name().ok_or_else(|| invalid(E::Missing))?;
    let root = path.parent().filter(|s| !s.as_os_str().is_empty()).unwrap_or(Path::new("."));

    let format = match path.extension().and_then(|e| e.to_str()) {
        Some("parquet") => Format::Parquet,
        Some("csv") => Format::Csv(Default::default()),
        _ => return Err(invalid(E::Unsupported)),
    };

    let context: [u8; 32] = Sha256::digest(b"millrace research feature and outcome").into();

    let dictionary =
        Registry::freeze(Namespace(context), vec![1, 2], 2, stop).map_err(|_| invalid(E::ResourceLimit))?;

    let encoding = Encoding::Text([("feature".into(), 0), ("label".into(), 1)].into());
    let codes = Crosswalk::new(dictionary.into(), encoding, 2, stop).map_err(|_| invalid(E::ResourceLimit))?;
    let ty = Type::number(Domain::Int);

    let mapping = Mapping {
        source: Source(0),
        context,
        fields: [
            ("role", Role::Identity(codes.into())),
            ("event", Role::Event),
            ("revision", Role::Revision),
            ("available", Role::Available),
            (
                "value",
                Role::Value {
                    id: VALUE,
                    ty: ty.clone(),
                    scale: None,
                    nullable: true,
                },
            ),
        ]
        .into_iter()
        .map(|(name, role)| Field { name: name.to_string(), role })
        .collect(),
    };

    let limits = Limits::default();

    let snapshot = format.open(root, Path::new(file), &mapping, limits, stop).map_err(|e| {
        let kind = match e {
            Error::Budget | Error::Cancelled => E::ResourceLimit,
            Error::Io(_) | Error::Location => E::Inaccessible,
            Error::Field(_) | Error::Schema => E::TypeMismatch,
            _ => E::Domain,
        };

        Issue::source(site, kind, path.to_string_lossy())
    })?;

    // Transfer the complete vintage history to the trusted scorer, which
    // enforces a different knowledge boundary at each decision and split.
    let all = |_, f: Fact| Some(f.available);
    let view = snapshot.view(Time::new(u64::MAX, u64::MAX), &all);
    let mut work = limits.rows;

    let mut transfer = |entity| {
        let mut series = Vec::new();

        view.publications::<millrace_data::Error>(entity, 0..u64::MAX, &mut work, stop, |row| {
            let fact = row.fact();

            let value = match row.value(VALUE, &ty)? {
                Some(ScalarValue::Integer(v)) => Some(v),
                None => None,
                _ => return Err(millrace_data::Error::InvalidColumn(VALUE)),
            };

            series.try_reserve(1).map_err(|_| millrace_data::Error::Limit)?;

            series.push(Observation {
                event: fact.key.event,
                available: fact.available.tick,
                revision: fact.revision.into(),
                value,
            });

            Ok(())
        })
        .map_err(|_| invalid(E::ResourceLimit))?;

        Ok::<_, Issue>(series)
    };

    let features = transfer(1)?;
    let labels = transfer(2)?;

    dataset.features = features;
    dataset.labels = labels;

    Ok(snapshot.fingerprint())
}
