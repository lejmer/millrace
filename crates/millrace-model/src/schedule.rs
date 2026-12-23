use millrace_core::{DeliveryId, InboxId, OccurrenceId};
use millrace_model_ir::{DeliveryIr, InboxIr, OccurrenceIr};
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use crate::ModelBuilder;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DuplicateEventDeclaration {
    Inbox(InboxId),
    Occurrence(OccurrenceId),
    Delivery(DeliveryId),
}

impl fmt::Display for DuplicateEventDeclaration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate event declaration {self:?}")
    }
}

impl Error for DuplicateEventDeclaration {}

impl ModelBuilder {
    pub fn declare_inbox(
        &mut self,
        id: InboxId,
        inbox: InboxIr,
    ) -> Result<(), DuplicateEventDeclaration> {
        let Entry::Vacant(slot) = self.ir.schedule.inboxes.entry(id) else {
            return Err(DuplicateEventDeclaration::Inbox(id));
        };
        slot.insert(inbox);
        Ok(())
    }

    pub fn declare_occurrence(
        &mut self,
        id: OccurrenceId,
        occurrence: OccurrenceIr,
    ) -> Result<(), DuplicateEventDeclaration> {
        let Entry::Vacant(slot) = self.ir.schedule.occurrences.entry(id) else {
            return Err(DuplicateEventDeclaration::Occurrence(id));
        };
        slot.insert(occurrence);
        Ok(())
    }

    pub fn declare_delivery(
        &mut self,
        id: DeliveryId,
        delivery: DeliveryIr,
    ) -> Result<(), DuplicateEventDeclaration> {
        let Entry::Vacant(slot) = self.ir.schedule.deliveries.entry(id) else {
            return Err(DuplicateEventDeclaration::Delivery(id));
        };
        slot.insert(delivery);
        Ok(())
    }
}
