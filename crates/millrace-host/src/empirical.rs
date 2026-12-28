//! Materialise required observation producers in a private study copy.
//! Preparation either succeeds in full or exposes no partial input set.
use crate::snapshots::Format;
use millrace_base::Cancellation;
use millrace_data::{Fact, Snapshot, Time};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_import::{Error, Field, Limits, Mapping, Role};
use millrace_model_ir::{
    data::{Evidence, Provider, Role as Logical, Source},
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
            let scale = match &column.ty {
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

            Role::Value { id, ty: column.ty.clone(), scale, nullable: false }
        }
    };

    Ok(Field { name: column.physical.to_string(), role })
}

fn load(root: &Path, source: &Source, stop: &dyn Cancellation) -> Result<Snapshot, Issue> {
    let format = match source.provider {
        Provider::Parquet => Format::Parquet,
        Provider::Csv => Format::Csv(Default::default()),
    };

    let context = Sha256::new()
        .chain_update(b"millrace.epoch-seconds.tai")
        .chain_update(source.schema.qualified().as_bytes())
        .finalize();

    let mapping = Mapping {
        source: millrace_data::Source(u64::from_le_bytes(context[..8].try_into().unwrap())),
        context: context.into(),
        fields: source.columns.iter().map(field).collect::<Result<_, _>>()?,
    };

    format
        .open(root, Path::new(&*source.location), &mapping, Limits::default(), stop)
        .map_err(|e| {
            let field = |i: usize, kind| Issue::new(source.columns.get(i).map_or(source.site, |c| c.site), kind);

            match e {
                Error::Field(i) => field(i, E::TypeMismatch),
                Error::Value { field: i, .. } => field(i, E::Domain),
                Error::Budget | Error::Cancelled => Issue::new(source.site, E::ResourceLimit),
                Error::Location | Error::Io(_) => Issue::source(source.site, E::Inaccessible, source.location.as_ref()),
                _ => Issue::new(source.site, E::Domain),
            }
        })
}

pub fn prepare<'a>(root: &Path, study: &'a Study, stop: &dyn Cancellation) -> Result<Cow<'a, Study>, Issue> {
    if !study.producers.values().any(|(p, _)| matches!(p, Producer::Observation { .. })) {
        return Ok(Cow::Borrowed(study));
    }

    let mut resolved = study.clone();
    let mut snapshots = BTreeMap::<SourceSpan, Snapshot>::new();

    for (producer, site) in resolved.producers.values_mut() {
        let Producer::Observation { query, evidence } = producer else {
            continue;
        };

        let source = &query.source;

        let snapshot = match snapshots.entry(source.site) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => e.insert(load(root, source, stop)?),
        };

        let delivery = |_, f: Fact| Some(f.available);
        let view = snapshot.view(Time::new(query.decision, 0), &delivery);

        let (start, end) = query
            .partition
            .as_ref()
            .map_or((0, query.event), |p| (p.start, query.event.min(p.end - 1)));

        let row = view
            .asof_from(0, start, end, None)
            .map_err(|_| Issue::new(*site, E::Domain))?
            .ok_or_else(|| Issue::new(*site, E::Missing).with_related(source.site))?;

        let ty = snapshot.ty(query.column).map_err(|_| Issue::new(*site, E::TypeMismatch))?;

        let value = row
            .value(query.column, ty)
            .map_err(|_| Issue::new(*site, E::TypeMismatch))?
            .ok_or_else(|| Issue::new(*site, E::Missing))?;

        let fact = row.fact();

        *evidence = Some(
            Evidence {
                value,
                fingerprint: snapshot.fingerprint(),
                event: fact.key.event,
                sequence: fact.key.sequence,
                revision: fact.revision,
                available: row.available().tick,
            }
            .into(),
        );
    }

    Ok(Cow::Owned(resolved))
}
