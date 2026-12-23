use millrace_core::{DeliveryId, InstanceId};
use millrace_diagnostics::ScheduleError;
use millrace_model_ir::{DeliveryIr, ModelIr, OccurrenceIr};
use millrace_symbols::InboxPolicy;

/// A distinct use of an occurrence. Validation resolves the recipient,
/// checks source access and verifies the policy for the whole due set.
#[derive(Clone, Copy, Debug)]
pub struct ResolvedDelivery {
    pub id: DeliveryId,
    pub delivery: DeliveryIr,
    pub occurrence: OccurrenceIr,
    pub recipient: InstanceId,
}

pub struct ValidatedSchedule {
    deliveries: Vec<ResolvedDelivery>,
}

impl ValidatedSchedule {
    pub fn deliveries(&self) -> &[ResolvedDelivery] {
        &self.deliveries
    }
}

/// Validate the complete external calendar independently of numerical roots.
pub fn validate_schedule(model: &ModelIr) -> Result<ValidatedSchedule, ScheduleError> {
    let schedule = &model.schedule;
    let mut deliveries = Vec::with_capacity(schedule.deliveries.len());
    for (&id, &delivery) in &schedule.deliveries {
        let &occurrence = schedule.occurrences.get(&delivery.occurrence).ok_or(
            ScheduleError::UnknownOccurrence {
                delivery: id,
                occurrence: delivery.occurrence,
            },
        )?;
        let inbox = schedule
            .inboxes
            .get(&delivery.inbox)
            .ok_or(ScheduleError::UnknownInbox {
                delivery: id,
                inbox: delivery.inbox,
            })?;
        if !inbox.sources.contains(&occurrence.source) {
            return Err(ScheduleError::UnauthorisedSource {
                delivery: id,
                inbox: delivery.inbox,
                source: occurrence.source,
            });
        }
        let actual = occurrence.payload.ty();
        if actual != inbox.payload {
            return Err(ScheduleError::IncompatiblePayload {
                delivery: id,
                occurrence: delivery.occurrence,
                inbox: delivery.inbox,
                expected: inbox.payload,
                actual,
            });
        }
        if delivery.available < occurrence.at {
            return Err(ScheduleError::PrematureDelivery {
                delivery: id,
                occurrence: delivery.occurrence,
                occurred: occurrence.at,
                available: delivery.available,
            });
        }
        match (inbox.policy, delivery.rank) {
            (InboxPolicy::Single | InboxPolicy::Collect, Some(_)) => {
                return Err(ScheduleError::UnexpectedRank {
                    delivery: id,
                    inbox: delivery.inbox,
                });
            }
            (InboxPolicy::FirstByRank, None) => {
                return Err(ScheduleError::MissingRank {
                    delivery: id,
                    inbox: delivery.inbox,
                });
            }
            _ => {}
        }
        deliveries.push(ResolvedDelivery {
            id,
            delivery,
            occurrence,
            recipient: inbox.recipient,
        });
    }

    // IDs give reproducible diagnostics and presentation. Equal priorities
    // are errors, even when both contenders have the same value.
    deliveries.sort_unstable_by_key(|r| {
        (
            r.delivery.available,
            r.recipient,
            r.delivery.inbox,
            r.delivery.rank,
            r.id,
        )
    });
    for pair in deliveries.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.delivery.available != b.delivery.available || a.delivery.inbox != b.delivery.inbox {
            continue;
        }
        let inbox = a.delivery.inbox;
        if a.delivery.rank.is_none() && schedule.inboxes[&inbox].policy == InboxPolicy::Single {
            return Err(ScheduleError::MultipleDeliveries {
                inbox,
                first: a.id,
                second: b.id,
            });
        }
        if let Some(rank) = a.delivery.rank
            && Some(rank) == b.delivery.rank
        {
            return Err(ScheduleError::AmbiguousRank {
                inbox: a.delivery.inbox,
                first: a.id,
                second: b.id,
                rank,
            });
        }
    }
    Ok(ValidatedSchedule { deliveries })
}
