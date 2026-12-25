use millrace_execution_ir::{DeliveryPlan, SchedulePlan};
use millrace_type_checker::ValidatedSchedule;

/// Preserve each delivery and the occurrence that produced it.
pub fn lower_to_schedule_plan(schedule: &ValidatedSchedule) -> SchedulePlan {
    let deliveries = schedule
        .deliveries()
        .iter()
        .map(|d| DeliveryPlan {
            id: d.id,
            occurrence: d.delivery.occurrence,
            source: d.occurrence.source,
            occurred: d.occurrence.at,
            payload: d.occurrence.payload,
            recipient: d.recipient,
            inbox: d.delivery.inbox,
            available: d.delivery.available,
            rank: d.delivery.rank,
        })
        .collect();

    SchedulePlan::from_parts(deliveries).expect("validated delivery order and identities")
}
