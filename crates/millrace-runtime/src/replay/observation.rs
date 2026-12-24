use super::{CheckpointError, NumericalBinding};
use crate::{ActivationError, CommittedBatch, SettlementAttempt, SettlementBatch, Simulation};
use millrace_backend::Selection;
use millrace_execution_ir::{CheckPlan, SettlementPlan};
use millrace_symbols::{EventType, ObservationSource, QuantityType, Unit};

pub(super) const ROW: Selection<'static> = Selection::Dense { start: 0, count: 1 };

/// Numerical and settlement plans can be prepared separately. Check their
/// join once before sharing the context, even if revision labels coincide.
pub(super) fn validate_binding(
    plan: &SettlementPlan,
    binding: NumericalBinding<'_>,
) -> Result<(), CheckpointError> {
    let numerical = binding.model.plan();
    let Some(check) = numerical.check() else {
        return Ok(());
    };
    let invalid = || CheckpointError::Incompatible("observation binding");
    if binding.instances != [check.reader] || binding.capacity == 0 {
        return Err(invalid());
    }
    let schedule = plan.schedule();
    let offsets = schedule.inbox_offsets(check.reader, check.inbox);
    if offsets.is_empty() {
        return Err(invalid());
    }
    let mut previous = None;
    for &offset in offsets {
        let mail = &schedule.deliveries()[offset];
        if mail.source != check.sender
            || mail.payload.ty() != EventType::Money(check.currency)
            || mail.rank.is_some()
            || previous == Some(mail.available)
        {
            return Err(invalid());
        }
        previous = Some(mail.available);
    }
    for read in &check.reads {
        let currency = match read.source {
            ObservationSource::PreBalance(id) => {
                let slot = read.account.ok_or_else(invalid)?;
                let a = plan.accounts().get(slot.index()).ok_or_else(invalid)?;
                if a.id != id
                    || (plan.owner() != check.reader
                        && a.reader.map(|r| plan.tables().readers[r.index()]) != Some(check.reader))
                {
                    return Err(invalid());
                }
                plan.currency()
            }
            ObservationSource::DeliveredMoney => check.currency,
            ObservationSource::External | ObservationSource::Intervention => continue,
        };
        if numerical.inputs()[read.input.index()].binding.ty
            != QuantityType::integer(Unit::Money(currency)).into()
        {
            return Err(invalid());
        }
    }
    Ok(())
}

#[inline]
pub(super) fn require_trigger(
    attempt: &SettlementAttempt<'_, '_>,
    check: &CheckPlan,
    selection: Selection<'_>,
) -> Result<i64, CheckpointError> {
    if matches!(
        selection,
        Selection::Dense { start: 0, count: 1 } | Selection::Sparse([0])
    ) && let Some(amount) = attempt.trigger(check)
    {
        return Ok(amount);
    }
    Err(CheckpointError::Activation(ActivationError::InvalidTrigger))
}

#[inline]
pub(super) fn publish<'run>(
    attempt: SettlementAttempt<'run, '_>,
    sim: &'run mut Simulation<'_>,
    amount: i64,
) -> Result<(SettlementBatch<'run>, &'run CommittedBatch), CheckpointError> {
    let result = sim
        .observe(attempt.pre_balances(), amount)
        .map_err(CheckpointError::Activation)?;
    Ok((attempt.commit(), result))
}
