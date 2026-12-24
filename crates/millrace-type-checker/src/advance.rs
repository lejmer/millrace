use crate::{ResolvedRequest, ValidatedSchedule};
use millrace_core::{ClaimId, InstanceId};
use millrace_diagnostics::LedgerError;
use millrace_model_ir::{AdvanceGuardIr, LedgerIr, ModelIr};
use millrace_symbols::{EventPayload, EventType, InboxPolicy, ObservationSource};

pub(super) fn validate_advances(
    model: &ModelIr,
    ledger: &LedgerIr,
    schedule: &ValidatedSchedule,
    requests: &[ResolvedRequest],
) -> Result<Vec<(ClaimId, usize)>, LedgerError> {
    let count = ledger.advances.len();
    if count == 0 {
        return Ok(Vec::new());
    }
    u32::try_from(count).map_err(|_| LedgerError::TooManyClaims(count))?;
    let calendar = schedule.deliveries();
    // Bulk indexes bound temporary storage by the rule count, even
    // when the calendar or notice table is much larger.
    let mut occurrences = Vec::with_capacity(count);
    let mut deliveries = Vec::with_capacity(count);
    let mut ports = Vec::with_capacity(count);
    let mut offers = Vec::with_capacity(count);
    for (&id, rule) in &ledger.advances {
        if ledger.claims.contains_key(&id) {
            return Err(LedgerError::DuplicateClaim(id));
        }
        if rule.lender == rule.borrower {
            return Err(LedgerError::SameAccount(id));
        }
        for account in [rule.lender, rule.borrower] {
            if !ledger.accounts.contains_key(&account) {
                return Err(LedgerError::UnknownAccount { claim: id, account });
            }
        }
        if model.schedule.occurrences.contains_key(&rule.request) {
            return Err(LedgerError::DuplicateOccurrence(rule.request));
        }
        if model.schedule.deliveries.contains_key(&rule.delivery) {
            return Err(LedgerError::DuplicateDelivery(rule.delivery));
        }
        occurrences.push(rule.request);
        deliveries.push(rule.delivery);
        ports.push((rule.inbox, id));
        offers.push((rule.offer, id, usize::MAX));
    }
    occurrences.sort_unstable();
    deliveries.sort_unstable();
    ports.sort_unstable();
    ports.dedup_by_key(|p| p.0);
    offers.sort_unstable();
    if let Some(pair) = occurrences.windows(2).find(|p| p[0] == p[1]) {
        return Err(LedgerError::DuplicateOccurrence(pair[1]));
    }
    if let Some(pair) = deliveries.windows(2).find(|p| p[0] == p[1]) {
        return Err(LedgerError::DuplicateDelivery(pair[1]));
    }
    if let Some(pair) = offers.windows(2).find(|p| p[0].0 == p[1].0) {
        return Err(LedgerError::InvalidOffer(pair[1].1));
    }
    for claim in ledger.claims.values() {
        if let Some(n) = claim.notice {
            if occurrences.binary_search(&n.occurrence).is_ok() {
                return Err(LedgerError::DuplicateOccurrence(n.occurrence));
            }
            if deliveries.binary_search(&n.delivery).is_ok() {
                return Err(LedgerError::DuplicateDelivery(n.delivery));
            }
        }
    }
    drop(occurrences);
    drop(deliveries);
    for (i, d) in calendar.iter().enumerate() {
        if let Ok(j) = ports.binary_search_by_key(&d.delivery.inbox, |p| p.0) {
            return Err(LedgerError::InvalidDrawInbox(ports[j].1));
        }
        if let Ok(j) = offers.binary_search_by_key(&d.id, |p| p.0) {
            offers[j].2 = i;
        }
    }
    drop(ports);
    offers.sort_unstable_by_key(|p| p.1);
    let mut uses = Vec::with_capacity(count);
    let mut withdrawals = Vec::with_capacity(count);
    let mut resolved = Vec::with_capacity(count);
    for ((&id, rule), &(_, _, i)) in ledger.advances.iter().zip(&offers) {
        let d = calendar.get(i).ok_or(LedgerError::InvalidOffer(id))?;
        let available = d.delivery.available;
        if !matches!(d.occurrence.payload, EventPayload::Money { currency, minor_units }
                if currency == ledger.currency && minor_units > 0)
            || d.delivery.rank.is_some()
            || d.occurrence.at >= available
        {
            return Err(LedgerError::InvalidOffer(id));
        }
        uses.push((d.delivery.occurrence, id));
        if rule.response_batches != 1 {
            return Err(LedgerError::UnsupportedResponse {
                debt: id,
                batches: rule.response_batches,
            });
        }
        let at = available
            .next_batch()
            .ok_or(LedgerError::InvalidOffer(id))?;
        validate_guard(model, ledger, id, d.recipient, rule)?;
        if !model.schedule.inboxes.get(&rule.inbox).is_some_and(|p| {
            p.payload == EventType::Money(ledger.currency)
                && p.recipient == d.occurrence.source
                && p.policy == InboxPolicy::Collect
                && p.sources.contains(&d.recipient)
        }) {
            return Err(LedgerError::InvalidDrawInbox(id));
        }
        // The next batch is the only possible exercise. No implicit priority
        // between a draw and another withdrawal from the same account.
        let payer = rule.lender;
        let key = |r: &ResolvedRequest| {
            (
                calendar[r.delivery_index].delivery.available,
                ledger.claims[&r.claim].payer,
            )
        };
        withdrawals.push((at, payer, id));
        if requests.binary_search_by_key(&(at, payer), key).is_ok() {
            return Err(LedgerError::CompetingAdvance {
                debt: id,
                payer,
                at,
            });
        }
        resolved.push((id, i));
    }
    uses.sort_unstable();
    if let Some(pair) = uses.windows(2).find(|p| p[0].0 == p[1].0) {
        return Err(LedgerError::InvalidOffer(pair[1].1));
    }
    withdrawals.sort_unstable();
    if let Some(pair) = withdrawals
        .windows(2)
        .find(|p| p[0].0 == p[1].0 && p[0].1 == p[1].1)
    {
        let (at, payer, debt) = pair[1];
        return Err(LedgerError::CompetingAdvance { debt, payer, at });
    }
    Ok(resolved)
}

fn validate_guard(
    model: &ModelIr,
    ledger: &LedgerIr,
    debt: ClaimId,
    reader: InstanceId,
    rule: &millrace_model_ir::AdvanceIr,
) -> Result<(), LedgerError> {
    match rule.guard {
        AdvanceGuardIr::Notice { claim, .. } => {
            if !ledger.claims.get(&claim).is_some_and(|c| {
                c.payee == rule.borrower
                    && c.notice
                        .is_some_and(|n| model.schedule.inboxes[&n.inbox].recipient == reader)
            }) {
                return Err(LedgerError::InvalidNoticeGuard(debt));
            }
        }
        AdvanceGuardIr::Greater { left, right } => {
            for source in [left, right] {
                let allowed = match source {
                    ObservationSource::DeliveredMoney => true,
                    ObservationSource::PreBalance(id) => {
                        crate::observation::balance_currency(model, reader, id)
                            == Some(ledger.currency)
                    }
                    ObservationSource::External | ObservationSource::Intervention => false,
                };
                if !allowed {
                    return Err(LedgerError::InvalidGuardRead { debt, source });
                }
            }
        }
    }
    Ok(())
}
