//! Exact replay of a fixed settlement calendar with optional numerical checks.
mod branch;
mod checkpoint;
mod journal;
mod manifest;
mod observation;
mod trace;

use crate::{
    ActivationError, CommittedBatch, PreparedModel, RunError, SettlementAttempt, SettlementBatch,
    SettlementRun, Simulation,
};
use journal::Journal;
use millrace_accounting::{OpeningBalances, PostingError};
use millrace_backend::Selection;
use millrace_core::{ColumnId, InstanceId};
use millrace_storage::ColumnData;
use millrace_symbols::ScalarValue;
use std::fmt;

pub use branch::BranchPoint;
pub use checkpoint::{Checkpoint, CheckpointManifest};
pub use trace::{
    CommitDifference, Difference, InboxDifference, PaymentDecision, TraceCommit, TraceCursor,
};

#[derive(Debug)]
pub enum CheckpointError {
    Format(&'static str),
    Incompatible(&'static str),
    Capacity,
    InvalidEdit { column: ColumnId, row: usize },
    MissingKernel,
    MissingActivation,
    Setup(RunError),
    Activation(ActivationError),
    Settlement(PostingError),
    Evidence { sequence: u64 },
    Io(std::io::Error),
}

impl From<std::io::Error> for CheckpointError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
impl fmt::Display for CheckpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "checkpoint error {self:?}")
    }
}
impl std::error::Error for CheckpointError {}

/// Host revision identities cover authored facts beyond the selected plans.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplayRevision {
    pub model: u64,
    pub calendar: u64,
    pub data: u64,
}

/// Immutable initial population. Row order is part of the input history.
#[derive(Clone, Copy)]
pub struct NumericalBinding<'a> {
    pub model: &'a PreparedModel<'a>,
    pub instances: &'a [InstanceId],
    pub columns: &'a [(ColumnId, ColumnData)],
    pub capacity: usize,
}

/// Compute compatibility stamps once and share the context across replicas.
#[derive(Clone, Copy)]
pub struct ReplayContext<'a> {
    opening: &'a OpeningBalances<'a>,
    kernel: Option<NumericalBinding<'a>>,
    revision: ReplayRevision,
    stamps: [u64; 3],
}

struct State<'a> {
    settlement: SettlementRun<'a>,
    simulation: Option<Simulation<'a>>,
    // A joint activation already counts as a settlement commit.
    independent: u64,
}

impl<'a> ReplayContext<'a> {
    pub fn new(
        revision: ReplayRevision,
        opening: &'a OpeningBalances<'a>,
        kernel: Option<NumericalBinding<'a>>,
    ) -> Result<Self, CheckpointError> {
        if let Some(binding) = kernel {
            observation::validate_binding(opening.plan(), binding)?;
        }
        Ok(Self {
            revision,
            opening,
            kernel,
            stamps: manifest::stamps(opening, kernel),
        })
    }

    fn initial(&self) -> Result<State<'a>, CheckpointError> {
        let simulation = self
            .kernel
            .map(|k| {
                let derived = k
                    .model
                    .plan()
                    .check()
                    .into_iter()
                    .flat_map(|check| check.reads.iter())
                    .filter(|read| read.source.is_derived())
                    .map(|read| (read.column, ColumnData::Integer(Box::new([0]))));
                k.model.start_bound(
                    k.instances.to_vec(),
                    k.columns.iter().cloned().chain(derived),
                    k.capacity,
                )
            })
            .transpose()
            .map_err(CheckpointError::Setup)?;
        Ok(State {
            independent: 0,
            settlement: SettlementRun::new(self.opening),
            simulation,
        })
    }

    /// The budget covers additional numerical commands and result evidence.
    /// Pure calendar commits consume no journal space.
    pub fn start(
        &self,
        run_id: u64,
        journal_bytes: usize,
    ) -> Result<ReplayRun<'a>, CheckpointError> {
        Ok(ReplayRun {
            context: *self,
            state: self.initial()?,
            journal: Journal::new(None, journal_bytes, self.kernel)?,
            run_id,
            parent: None,
        })
    }
}

/// Exclusive owner of both publications and the command journal. Expose
/// immutable run views only, so no successful activation can evade capture.
pub struct ReplayRun<'a> {
    context: ReplayContext<'a>,
    state: State<'a>,
    journal: Journal,
    run_id: u64,
    parent: Option<(u64, u64, u64)>,
}

impl<'a> ReplayRun<'a> {
    pub fn settlement(&self) -> &SettlementRun<'a> {
        &self.state.settlement
    }
    pub fn simulation(&self) -> Option<&Simulation<'a>> {
        self.state.simulation.as_ref()
    }
    pub fn run_id(&self) -> u64 {
        self.run_id
    }

    /// Apply and record a host-authorised input edit at this boundary.
    pub fn edit(
        &mut self,
        column: ColumnId,
        row: usize,
        value: ScalarValue,
    ) -> Result<(), CheckpointError> {
        self.journal.edit(
            &mut self.state.simulation,
            self.state.settlement.sequence(),
            column,
            row,
            value,
        )
    }

    pub fn activate(
        &mut self,
        selection: Selection<'_>,
    ) -> Result<&CommittedBatch, CheckpointError> {
        let sim = self
            .state
            .simulation
            .as_mut()
            .ok_or(CheckpointError::MissingKernel)?;
        self.journal
            .check_space(self.state.settlement.sequence(), selection)?;
        let result = sim
            .activate(selection)
            .map_err(CheckpointError::Activation)?;
        self.journal
            .record(self.state.settlement.sequence(), false, selection, result);
        self.state.independent += 1;
        Ok(result)
    }

    pub fn stage_next(
        &mut self,
        through_second: u64,
    ) -> Result<Option<RecordedAttempt<'_, 'a>>, CheckpointError> {
        let sequence = self.state.settlement.sequence();
        let attempt = self
            .state
            .settlement
            .stage_next(through_second)
            .map_err(CheckpointError::Settlement)?;
        Ok(attempt.map(|attempt| RecordedAttempt {
            attempt,
            sequence,
            journal: &mut self.journal,
            simulation: &mut self.state.simulation,
        }))
    }
}

/// Edits are recorded independently and survive abandoning this attempt.
/// Evaluation and settlement publish together only on success.
#[must_use]
pub struct RecordedAttempt<'run, 'a> {
    attempt: SettlementAttempt<'run, 'a>,
    sequence: u64,
    journal: &'run mut Journal,
    simulation: &'run mut Option<Simulation<'a>>,
}

impl<'run, 'a> RecordedAttempt<'run, 'a> {
    pub fn pending(&self) -> &SettlementAttempt<'run, 'a> {
        &self.attempt
    }
    pub fn edit(
        &mut self,
        column: ColumnId,
        row: usize,
        value: ScalarValue,
    ) -> Result<(), CheckpointError> {
        self.journal
            .edit(self.simulation, self.sequence, column, row, value)
    }
    /// Run any required check. The host cannot commit only the cash half.
    pub fn commit(self) -> Result<SettlementBatch<'run>, CheckpointError> {
        if let Some(check) = self.simulation.as_ref().and_then(|s| s.plan().check())
            && let Some(amount) = self.attempt.trigger(check)
        {
            return Ok(self.commit_observation(amount)?.0);
        }
        Ok(self.attempt.commit())
    }

    fn commit_observation(
        self,
        amount: i64,
    ) -> Result<(SettlementBatch<'run>, &'run CommittedBatch), CheckpointError> {
        let selection = observation::ROW;
        self.journal.check_space(self.sequence, selection)?;
        let sim = self.simulation.as_mut().expect("bound checker");
        let (batch, result) = observation::publish(self.attempt, sim, amount)?;
        self.journal.record(self.sequence, true, selection, result);
        Ok((batch, result))
    }
    pub fn commit_checked(
        self,
        selection: Selection<'_>,
    ) -> Result<(SettlementBatch<'run>, &'run CommittedBatch), CheckpointError> {
        if let Some(check) = self.simulation.as_ref().and_then(|s| s.plan().check()) {
            let amount = observation::require_trigger(&self.attempt, check, selection)?;
            return self.commit_observation(amount);
        }
        let sim = self
            .simulation
            .as_mut()
            .ok_or(CheckpointError::MissingKernel)?;
        self.journal.check_space(self.sequence, selection)?;
        let (batch, result) = self
            .attempt
            .stage_check(sim, selection)
            .map_err(CheckpointError::Activation)?
            .commit();
        self.journal.record(self.sequence, true, selection, result);
        Ok((batch, result))
    }
}
