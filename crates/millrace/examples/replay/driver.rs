use super::scenario::{AMOUNT, CASH, CHECKER, DUE, FUND, amount};
use millrace::{CheckpointError, ColumnId, ReplayRun, ScalarValue, Selection};

/// Load the two authorised pre-state values using the same domain rules
/// as the settlement example. The replay log records both input edits.
pub fn step(run: &mut ReplayRun<'_>) -> Result<bool, CheckpointError> {
    let Some(mut pending) = run.stage_next(u64::MAX)? else {
        return Ok(false);
    };
    if let Some(mail) = pending.pending().inbox(CHECKER, DUE).next() {
        let cash = pending
            .pending()
            .balance(CHECKER, FUND)
            .expect("checker reads fund");
        pending.edit(ColumnId(CASH.0), 0, ScalarValue::Integer(cash))?;
        pending.edit(ColumnId(AMOUNT.0), 0, ScalarValue::Integer(amount(&mail)))?;
        pending.commit_checked(Selection::Dense { start: 0, count: 1 })?;
    } else {
        pending.commit();
    }
    Ok(true)
}
