use millrace::{CheckpointError, ReplayRun};

/// The plan determines which deliveries require numerical publication.
pub fn step(run: &mut ReplayRun<'_>) -> Result<bool, CheckpointError> {
    let Some(attempt) = run.stage_next(u64::MAX)? else {
        return Ok(false);
    };

    attempt.commit()?;

    Ok(true)
}
