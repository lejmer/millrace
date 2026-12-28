//! Host-side observation binding. Resolve a port once. Keep the snapshot
//! out of the numerical program and evaluate at each decision boundary.
use millrace_core::{ColumnId, InputId};
use millrace_data::{Access, Error, Fact, Key, Snapshot, Source, Time};
use millrace_diagnostics::{Issue, SourceSpan};
use millrace_model_ir::BoundModel;
use millrace_runtime::Cell;
use millrace_symbols::Type;

#[derive(Debug)]
pub enum Failure {
    UnknownPort,
    NotObservation(InputId),
    Source(Error),
    Incompatible(SourceSpan, ColumnId),
    Absent(SourceSpan),
    Null(SourceSpan, Key),
    Invalid(Issue),
}

#[derive(Clone, Copy)]
pub enum Selection {
    Exact(Key),
    AsOf {
        entity: u64,
        event: u64,
        max_age: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub port: InputId,
    pub source: Source,
    pub fact: Fact,
    pub available: Time,
    pub value: Cell,
}

pub struct Binding<'a> {
    port: InputId,
    ty: &'a Type,
    site: SourceSpan,
    snapshot: &'a Snapshot,
    column: ColumnId,
}

impl<'a> Binding<'a> {
    pub fn prepare(
        model: &'a BoundModel,
        port: &str,
        snapshot: &'a Snapshot,
        column: ColumnId,
    ) -> Result<Self, Failure> {
        let (id, ty) = model.ports.get(port).ok_or(Failure::UnknownPort)?;

        if !model.observations.contains(id) {
            return Err(Failure::NotObservation(*id));
        }

        let site = *model.port_sites.get(id).ok_or(Failure::UnknownPort)?;

        if snapshot.ty(column).map_err(Failure::Source)? != ty {
            return Err(Failure::Incompatible(site, column));
        }

        Ok(Self { port: *id, ty, site, snapshot, column })
    }

    /// The caller stages a successful reading alongside other inputs.
    /// No worker state, model values or history change on lookup failure.
    pub fn read(&self, decision: Time, access: &dyn Access, selection: Selection) -> Result<Reading, Failure> {
        let view = self.snapshot.view(decision, access);

        let row = match selection {
            Selection::Exact(key) => view.exact(key),
            Selection::AsOf { entity, event, max_age } => view.asof(entity, event, max_age).map_err(Failure::Source)?,
        }
        .ok_or(Failure::Absent(self.site))?;

        let fact = row.fact();

        let value = row
            .value(self.column, self.ty)
            .map_err(Failure::Source)?
            .ok_or(Failure::Null(self.site, fact.key))?;

        Ok(Reading {
            port: self.port,
            source: row.source(),
            fact,
            available: row.available(),
            value: millrace_experiments::cases::cell(value, self.site).map_err(Failure::Invalid)?,
        })
    }
}

mod reader;

pub use reader::Reader;
