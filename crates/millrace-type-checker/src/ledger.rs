use millrace_core::{ClaimId, DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_diagnostics::LedgerError;
use millrace_model_ir::{LedgerIr, ModelIr, NoticeIr};
use millrace_symbols::{EventPayload, EventType, InboxPolicy};

use crate::{ValidatedSchedule, validate_schedule};

pub struct ValidatedSettlement<'a> {
    model: &'a ModelIr,
    schedule: ValidatedSchedule,
    owner: InstanceId,
    requests: Vec<ResolvedRequest>,
    advances: Vec<(ClaimId, usize)>,
    notice_count: usize,
    reader_count: usize,
}

impl ValidatedSettlement<'_> {
    pub fn schedule(&self) -> &ValidatedSchedule {
        &self.schedule
    }
    pub fn ledger(&self) -> &LedgerIr {
        self.model.ledger.as_ref().expect("checked ledger")
    }
    pub fn owner(&self) -> InstanceId {
        self.owner
    }
    pub fn requests(&self) -> &[ResolvedRequest] {
        &self.requests
    }
    pub fn notice_recipient(&self, inbox: InboxId) -> Option<InstanceId> {
        self.model.schedule.inboxes.get(&inbox).map(|p| p.recipient)
    }
    /// Debt identity and authorised offer's offset in the external calendar.
    pub fn advances(&self) -> &[(ClaimId, usize)] {
        &self.advances
    }
    pub fn reader_count(&self) -> usize {
        self.reader_count
    }
    pub fn notice_count(&self) -> usize {
        self.notice_count
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedRequest {
    /// Offset in the validated calendar, before reordering requests for posting.
    pub delivery_index: usize,
    pub claim: ClaimId,
}

// Retain the earliest second use in claim order, even when a smaller
// identifier collides later. The validation loop below decides which
// diagnostic wins, including ties with other errors on the same claim.
fn first_duplicate(
    ledger: &LedgerIr,
    scratch: &mut Vec<(u64, ClaimId)>,
    key: impl Fn(NoticeIr) -> u64,
) -> Option<ClaimId> {
    scratch.clear();
    scratch.extend(
        ledger
            .claims
            .iter()
            .filter_map(|(&id, c)| c.notice.map(|n| (key(n), id))),
    );
    scratch.sort_unstable();
    scratch
        .windows(2)
        .filter(|p| p[0].0 == p[1].0)
        .map(|p| p[1].1)
        .min()
}

// A strictly increasing prefix proves uniqueness with constant space.
// On the first inversion check the entire table once, including that prefix.
// Report collisions only when the validation loop reaches the failed claim.
enum NoticeOrder {
    Increasing(Option<(OccurrenceId, DeliveryId)>),
    Checked {
        occurrence: Option<ClaimId>,
        delivery: Option<ClaimId>,
    },
}

impl NoticeOrder {
    fn check(
        &mut self,
        model: &ModelIr,
        ledger: &LedgerIr,
        id: ClaimId,
        n: NoticeIr,
    ) -> Result<(), LedgerError> {
        if let Self::Increasing(last) = self {
            if last.is_none_or(|(o, d)| n.occurrence > o && n.delivery > d) {
                *last = Some((n.occurrence, n.delivery));
            } else {
                let count = ledger
                    .claims
                    .values()
                    .filter(|c| c.notice.is_some())
                    .count();
                let mut scratch = Vec::with_capacity(count);
                *self = Self::Checked {
                    occurrence: first_duplicate(ledger, &mut scratch, |n| n.occurrence.0),
                    delivery: first_duplicate(ledger, &mut scratch, |n| n.delivery.0),
                };
            }
        }
        if matches!(self, Self::Checked {occurrence:Some(claim),..} if *claim==id)
            || model.schedule.occurrences.contains_key(&n.occurrence)
        {
            return Err(LedgerError::DuplicateOccurrence(n.occurrence));
        }
        if matches!(self, Self::Checked {delivery:Some(claim),..} if *claim==id)
            || model.schedule.deliveries.contains_key(&n.delivery)
        {
            return Err(LedgerError::DuplicateDelivery(n.delivery));
        }
        Ok(())
    }
}

fn check_capacity(accounts: usize, claims: usize, deliveries: usize) -> Result<(), LedgerError> {
    u32::try_from(accounts).map_err(|_| LedgerError::TooManyAccounts(accounts))?;
    u32::try_from(claims).map_err(|_| LedgerError::TooManyClaims(claims))?;
    u32::try_from(deliveries).map_err(|_| LedgerError::TooManyDeliveries(deliveries))?;
    Ok(())
}

pub fn validate_settlement(model: &ModelIr) -> Result<ValidatedSettlement<'_>, LedgerError> {
    let ledger = model.ledger.as_ref().ok_or(LedgerError::MissingLedger)?;
    check_capacity(
        ledger.accounts.len(),
        ledger.claims.len(),
        model.schedule.deliveries.len(),
    )?;
    let schedule = validate_schedule(model).map_err(LedgerError::Schedule)?;
    let ports = &model.schedule.inboxes;
    let port = ports
        .get(&ledger.requests)
        .filter(|p| p.payload == EventType::Claim && p.policy == InboxPolicy::Collect)
        .ok_or(LedgerError::InvalidRequestInbox(ledger.requests))?;
    let owner = port.recipient;
    let mut reader_count = 0;
    for (&id, account) in &ledger.accounts {
        reader_count += usize::from(account.reader.is_some());
        if account.opening_minor < 0 {
            return Err(LedgerError::NegativeOpening(id));
        }
    }
    let mut notice_count = 0;
    let mut order = NoticeOrder::Increasing(None);
    let mut notice_ports = Vec::new();
    for (&id, claim) in &ledger.claims {
        if claim.amount_minor <= 0 {
            return Err(LedgerError::InvalidAmount(id));
        }
        if claim.payer == claim.payee {
            return Err(LedgerError::SameAccount(id));
        }
        for account in [claim.payer, claim.payee] {
            if !ledger.accounts.contains_key(&account) {
                return Err(LedgerError::UnknownAccount { claim: id, account });
            }
        }
        if let Some(n) = claim.notice {
            if n.inbox == ledger.requests
                || !ports.get(&n.inbox).is_some_and(|p| {
                    p.payload == EventType::Claim
                        && p.policy == InboxPolicy::Collect
                        && p.sources.contains(&owner)
                })
            {
                return Err(LedgerError::InvalidNoticeInbox {
                    claim: id,
                    inbox: n.inbox,
                });
            }
            order.check(model, ledger, id, n)?;
            notice_count += 1;
            if notice_ports.last() != Some(&n.inbox) {
                notice_ports.push(n.inbox);
            }
        }
    }

    notice_ports.sort_unstable();
    notice_ports.dedup();
    let count = schedule
        .deliveries()
        .iter()
        .filter(|d| d.delivery.inbox == ledger.requests)
        .count();
    let mut requests = Vec::with_capacity(count);
    for (delivery_index, d) in schedule.deliveries().iter().enumerate() {
        if notice_ports.binary_search(&d.delivery.inbox).is_ok() {
            return Err(LedgerError::ExternalNotice {
                delivery: d.id,
                inbox: d.delivery.inbox,
            });
        }
        if d.delivery.inbox != ledger.requests {
            continue;
        }
        let EventPayload::Claim(claim) = d.occurrence.payload else {
            unreachable!("checked request type")
        };
        let declaration = ledger.claims.get(&claim).ok_or(LedgerError::UnknownClaim {
            delivery: d.id,
            claim,
        })?;
        let request = ResolvedRequest {
            delivery_index,
            claim,
        };
        requests.push((declaration.payer, declaration.priority, request));
    }

    drop(notice_ports);
    let at = |r: ResolvedRequest| schedule.deliveries()[r.delivery_index].delivery.available;
    // Only copies targeting the very same claim may use IDs to choose
    // their diagnostic order. Distinct competing claims need explicit ranks.
    requests.sort_unstable_by_key(|(payer, priority, r)| {
        (at(*r), *payer, *priority, r.claim, r.delivery_index)
    });
    for pair in requests.windows(2) {
        let (payer, pa, a) = pair[0];
        let (other, pb, b) = pair[1];
        if at(a) == at(b) && payer == other && a.claim != b.claim && (pa.is_none() || pa == pb) {
            return Err(LedgerError::AmbiguousPriority {
                payer,
                at: at(a),
                first: a.claim,
                second: b.claim,
            });
        }
    }
    let requests: Vec<_> = requests.into_iter().map(|(_, _, r)| r).collect();
    let advances = crate::advance::validate_advances(model, ledger, &schedule, &requests)?;
    Ok(ValidatedSettlement {
        model,
        schedule,
        owner,
        requests,
        advances,
        notice_count,
        reader_count,
    })
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::{LedgerError, check_capacity};

    #[test]
    fn excessive_table_lengths_fail_before_lowering() {
        let max = u32::MAX as usize;
        assert_eq!(check_capacity(max, max, max), Ok(()));
        assert_eq!(
            check_capacity(max + 1, 0, 0),
            Err(LedgerError::TooManyAccounts(max + 1))
        );
        assert_eq!(
            check_capacity(0, max + 1, 0),
            Err(LedgerError::TooManyClaims(max + 1))
        );
        assert_eq!(
            check_capacity(0, 0, max + 1),
            Err(LedgerError::TooManyDeliveries(max + 1))
        );
    }
}
