//! A validated projection lives for one fit or evaluation, including all
//! folds. No validation may run before permission and vintage selection.
use super::Error;
use crate::{Limits, Machine, compile_routines};
use millrace_core::ColumnId;
use millrace_data::{Access, Observation, Snapshot};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_expression_ir::routine::Data;
use millrace_model_ir::data::{Role, Source};

pub struct Projection<'a> {
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) access: &'a dyn Access,
    pub(crate) column: ColumnId,
    validator: Option<Validator<'a>>,
}

struct Validator<'a> {
    source: &'a Source,
    machine: Machine<'a>,
    arguments: Vec<Data>,
    work: usize,
}

impl<'a> Projection<'a> {
    pub(crate) fn physical(snapshot: &'a Snapshot, access: &'a dyn Access, column: ColumnId) -> Self {
        Self { snapshot, access, column, validator: None }
    }

    /// Keep compiled code and reusable row slots outside the cursor.
    /// Unconstrained payloads stay on the direct numeric path.
    pub fn checked<T>(
        snapshot: &Snapshot,
        access: &dyn Access,
        column: ColumnId,
        source: &Source,
        work: usize,
        run: impl FnOnce(&mut Projection<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let Some(ir) = &source.validator else {
            return run(&mut Projection::physical(snapshot, access, column));
        };

        let plan = compile_routines(ir).map_err(|e| Error::Contract(e.diagnostic(source.site)))?;
        let machine = Machine::prepare(&plan, Limits::default()).ok_or(Error::Limit)?;
        let width = source.columns.iter().filter(|c| matches!(c.role, Role::Value(_))).count();

        let validator = Validator {
            source,
            machine,
            arguments: vec![Data::Absent; width],
            work,
        };

        run(&mut Projection {
            snapshot,
            access,
            column,
            validator: Some(validator),
        })
    }

    pub(crate) fn validate(&mut self, row: Observation<'_>) -> Result<(), Error> {
        if let Some(check) = &mut self.validator {
            check.apply(row)?;
        }

        Ok(())
    }
}

impl Validator<'_> {
    fn apply(&mut self, row: Observation<'_>) -> Result<(), Error> {
        let values = &mut self.arguments;

        self.work = self.work.checked_sub(values.len()).ok_or(Error::Limit)?;

        for field in &self.source.columns {
            if let Role::Value(id) = field.role {
                let slot = values
                    .get_mut(usize::try_from(id.0).map_err(|_| Error::Alignment)?)
                    .ok_or(Error::Alignment)?;

                *slot = crate::observations::decode(row, id, &field.ty)
                    .map_err(|_| Error::Contract(Issue::new(field.site, E::Domain)))?;
            }
        }

        self.machine
            .evaluate_metered(0, values, None, &mut self.work)
            .map_err(|failure| {
                let issue = crate::selection::failure(failure, self.source.site, false);

                Error::Contract(issue.with_related(self.source.site))
            })?;

        Ok(())
    }
}
