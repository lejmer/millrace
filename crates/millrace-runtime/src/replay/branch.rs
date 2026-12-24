//! In-process branching at a borrowed, committed boundary.
use super::journal::{Commands, Journal};
use super::{Checkpoint, CheckpointError, CommitDifference, ReplayRun, State, TraceCursor};

/// Seal the journal once. The parent itself holds the reusable state.
/// Children may outlive this borrow and never share mutable storage.
pub struct BranchPoint<'run, 'plan> {
    source: &'run ReplayRun<'plan>,
    cut: Checkpoint,
}

impl<'plan> ReplayRun<'plan> {
    pub fn branch_point(&self) -> BranchPoint<'_, 'plan> {
        BranchPoint {
            source: self,
            cut: self.checkpoint(),
        }
    }
}

impl<'plan> BranchPoint<'_, 'plan> {
    pub fn checkpoint(&self) -> &Checkpoint {
        &self.cut
    }

    fn fork_state(&self) -> State<'plan> {
        let state = &self.source.state;
        State {
            settlement: state.settlement.fork(),
            simulation: state.simulation.as_ref().map(|s| s.fork()),
            independent: state.independent,
        }
    }

    /// Reuse only the parent's pinned context. Changing a revision,
    /// opening or plan requires its own context and compatibility checks.
    pub fn branch(
        &self,
        child_id: u64,
        additional_bytes: usize,
    ) -> Result<ReplayRun<'plan>, CheckpointError> {
        let parent = self.cut.child_lineage(child_id)?;
        let context = self.source.context;
        let journal = Journal::new(Some(self.cut.clone()), additional_bytes, context.kernel)?;
        Ok(ReplayRun {
            context,
            journal,
            state: self.fork_state(),
            run_id: child_id,
            parent: Some(parent),
        })
    }

    /// Compare just the continuations when both runs derive from this
    /// exact cut and bindings. Otherwise compare from the very beginning.
    pub fn first_divergence(
        &self,
        left: &ReplayRun<'_>,
        right: &ReplayRun<'_>,
    ) -> Result<Option<CommitDifference>, CheckpointError> {
        let (Some(a), Some(b)) = (self.suffix(left), self.suffix(right)) else {
            return left.first_divergence(right);
        };
        let cursor = |suffix, end| {
            TraceCursor::from_state(
                self.source.context,
                self.fork_state(),
                Commands::new([suffix, &[]]),
                end,
            )
        };
        let offset = self.source.settlement().sequence() + self.source.state.independent;
        left.compare_from(
            right,
            cursor(a, left.settlement().sequence()),
            cursor(b, right.settlement().sequence()),
            offset,
        )
    }

    fn suffix<'a>(&self, run: &'a ReplayRun<'_>) -> Option<&'a [u8]> {
        let a = self.source.context;
        let b = run.context;
        if a.revision != b.revision || !std::ptr::eq(a.opening, b.opening) {
            return None;
        }
        match (a.kernel, b.kernel) {
            (None, None) => {}
            (Some(x), Some(y))
                if std::ptr::eq(x.model, y.model)
                    && std::ptr::eq(x.instances, y.instances)
                    && std::ptr::eq(x.columns, y.columns)
                    && x.capacity == y.capacity => {}
            _ => return None,
        }
        run.journal.suffix_after(&self.cut)
    }
}
