use std::collections::BTreeSet;

use millrace_core::{ClaimId, DeliveryId, InstanceId, OccurrenceId};
use millrace_diagnostics::LedgerError;
use millrace_model_ir::{LedgerIr, ModelIr};
use millrace_symbols::{EventPayload, EventType, InboxPolicy, LogicalInstant};

use crate::{ValidatedSchedule, validate_schedule};

pub struct ValidatedSettlement<'a> {
    model: &'a ModelIr,
    schedule: ValidatedSchedule,
    owner: InstanceId,
    requests: Vec<ResolvedRequest>,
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
    pub fn notice_recipient(&self, claim: ClaimId) -> Option<InstanceId> {
        let route = self.ledger().claims.get(&claim)?.notice?;
        Some(self.model.schedule.inboxes[&route.inbox].recipient)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedRequest {
    pub at: LogicalInstant,
    pub delivery: DeliveryId,
    pub occurrence: OccurrenceId,
    pub claim: ClaimId,
}

pub fn validate_settlement(model: &ModelIr) -> Result<ValidatedSettlement<'_>, LedgerError> {
    let ledger = model.ledger.as_ref().ok_or(LedgerError::MissingLedger)?;
    let schedule = validate_schedule(model).map_err(LedgerError::Schedule)?;
    let ports = &model.schedule.inboxes;
    let port = ports
        .get(&ledger.requests)
        .filter(|p| p.payload == EventType::Claim && p.policy == InboxPolicy::Collect)
        .ok_or(LedgerError::InvalidRequestInbox(ledger.requests))?;
    let owner = port.recipient;
    for (&id, account) in &ledger.accounts {
        if account.opening_minor < 0 {
            return Err(LedgerError::NegativeOpening(id));
        }
    }
    let mut occurrences = BTreeSet::new();
    let mut deliveries = BTreeSet::new();
    let mut notice_ports = BTreeSet::new();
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
            if model.schedule.occurrences.contains_key(&n.occurrence)
                || !occurrences.insert(n.occurrence)
            {
                return Err(LedgerError::DuplicateOccurrence(n.occurrence));
            }
            if model.schedule.deliveries.contains_key(&n.delivery) || !deliveries.insert(n.delivery)
            {
                return Err(LedgerError::DuplicateDelivery(n.delivery));
            }
            notice_ports.insert(n.inbox);
        }
    }

    let count = schedule
        .deliveries()
        .iter()
        .filter(|d| d.delivery.inbox == ledger.requests)
        .count();
    let mut requests = Vec::with_capacity(count);
    for d in schedule.deliveries() {
        if notice_ports.contains(&d.delivery.inbox) {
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
            at: d.delivery.available,
            delivery: d.id,
            occurrence: d.delivery.occurrence,
            claim,
        };
        requests.push((declaration.payer, declaration.priority, request));
    }

    // Only copies targeting the very same claim may use IDs to choose
    // their diagnostic order. Distinct competing claims need explicit ranks.
    requests.sort_unstable_by_key(|(payer, priority, r)| {
        (r.at, *payer, *priority, r.claim, r.delivery)
    });
    for pair in requests.windows(2) {
        let (payer, pa, a) = pair[0];
        let (other, pb, b) = pair[1];
        if a.at == b.at && payer == other && a.claim != b.claim && (pa.is_none() || pa == pb) {
            return Err(LedgerError::AmbiguousPriority {
                payer,
                at: a.at,
                first: a.claim,
                second: b.claim,
            });
        }
    }
    let requests = requests.into_iter().map(|(_, _, r)| r).collect();
    Ok(ValidatedSettlement {
        model,
        schedule,
        owner,
        requests,
    })
}
