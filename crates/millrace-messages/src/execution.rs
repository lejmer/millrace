use millrace_diagnostics::{LedgerError, ScheduleError};
use millrace_symbols::{EventType, LogicalInstant, ObservationSource};

use crate::catalogue::{Locale, Message};

pub fn render_ledger(error: &LedgerError, locale: Locale) -> String {
    match *error {
        LedgerError::Schedule(error) => render_schedule(&error, locale),
        LedgerError::MissingLedger => locale.text(Message::MissingLedger),
        LedgerError::InvalidOffer(claim) => locale.text(Message::InvalidOffer { claim: &claim.0.to_string() }),
        LedgerError::InvalidNoticeGuard(claim) => locale.text(Message::NoticeGuard { claim: &claim.0.to_string() }),
        LedgerError::InvalidGuardRead { debt, source } => locale.text(Message::GuardRead {
            debt: &debt.0.to_string(),
            source: &origin(source, locale),
        }),
        LedgerError::UnsupportedResponse { debt, batches } => locale.text(Message::ResponseDelay {
            debt: &debt.0.to_string(),
            batches: &batches.to_string(),
        }),
        LedgerError::InvalidDrawInbox(claim) => locale.text(Message::DrawInbox { claim: &claim.0.to_string() }),
        LedgerError::DuplicateClaim(claim) => locale.text(Message::DuplicateClaim { claim: &claim.0.to_string() }),
        LedgerError::CompetingAdvance { debt, payer, at } => locale.text(Message::CompetingAdvance {
            debt: &debt.0.to_string(),
            payer: &payer.0.to_string(),
            at: &instant(at),
        }),
        LedgerError::TooManyAccounts(count) => locale.text(Message::TooManyAccounts { count: &count.to_string() }),
        LedgerError::TooManyClaims(count) => locale.text(Message::TooManyClaims { count: &count.to_string() }),
        LedgerError::TooManyDeliveries(count) => locale.text(Message::TooManyDeliveries { count: &count.to_string() }),
        LedgerError::InvalidRequestInbox(inbox) => locale.text(Message::RequestInbox { inbox: &inbox.0.to_string() }),
        LedgerError::NegativeOpening(account) => {
            locale.text(Message::NegativeOpening { account: &account.0.to_string() })
        }
        LedgerError::InvalidAmount(claim) => locale.text(Message::InvalidAmount { claim: &claim.0.to_string() }),
        LedgerError::SameAccount(claim) => locale.text(Message::SameAccount { claim: &claim.0.to_string() }),
        LedgerError::UnknownAccount { claim, account } => locale.text(Message::UnknownAccount {
            claim: &claim.0.to_string(),
            account: &account.0.to_string(),
        }),
        LedgerError::UnknownClaim { delivery, claim } => locale.text(Message::UnknownClaim {
            delivery: &delivery.0.to_string(),
            claim: &claim.0.to_string(),
        }),
        LedgerError::InvalidNoticeInbox { claim, inbox } => locale.text(Message::NoticeInbox {
            inbox: &inbox.0.to_string(),
            claim: &claim.0.to_string(),
        }),
        LedgerError::ExternalNotice { delivery, inbox } => locale.text(Message::ExternalNotice {
            delivery: &delivery.0.to_string(),
            inbox: &inbox.0.to_string(),
        }),
        LedgerError::DuplicateOccurrence(id) => locale.text(Message::DuplicateOccurrence { id: &id.0.to_string() }),
        LedgerError::DuplicateDelivery(id) => locale.text(Message::DuplicateDelivery { id: &id.0.to_string() }),
        LedgerError::AmbiguousPriority { payer, at, first, second } => locale.text(Message::AmbiguousPriority {
            first: &first.0.to_string(),
            second: &second.0.to_string(),
            payer: &payer.0.to_string(),
            at: &instant(at),
        }),
    }
}

pub fn render_schedule(error: &ScheduleError, locale: Locale) -> String {
    match *error {
        ScheduleError::UnknownOccurrence { delivery, occurrence } => locale.text(Message::UnknownOccurrence {
            delivery: &delivery.0.to_string(),
            occurrence: &occurrence.0.to_string(),
        }),
        ScheduleError::UnknownInbox { delivery, inbox } => locale.text(Message::UnknownInbox {
            delivery: &delivery.0.to_string(),
            inbox: &inbox.0.to_string(),
        }),
        ScheduleError::UnauthorisedSource { delivery, inbox, source } => locale.text(Message::UnauthorisedSource {
            source: &source.0.to_string(),
            delivery: &delivery.0.to_string(),
            inbox: &inbox.0.to_string(),
        }),
        ScheduleError::IncompatiblePayload { delivery, occurrence, inbox, expected, actual } => {
            locale.text(Message::IncompatiblePayload {
                delivery: &delivery.0.to_string(),
                occurrence: &occurrence.0.to_string(),
                actual: &payload(actual, locale),
                inbox: &inbox.0.to_string(),
                expected: &payload(expected, locale),
            })
        }
        ScheduleError::PrematureDelivery { delivery, occurrence, occurred, available } => {
            locale.text(Message::PrematureDelivery {
                delivery: &delivery.0.to_string(),
                available: &instant(available),
                occurrence: &occurrence.0.to_string(),
                occurred: &instant(occurred),
            })
        }
        ScheduleError::MissingRank { delivery, inbox } => locale.text(Message::MissingRank {
            delivery: &delivery.0.to_string(),
            inbox: &inbox.0.to_string(),
        }),
        ScheduleError::UnexpectedRank { delivery, inbox } => locale.text(Message::UnexpectedRank {
            delivery: &delivery.0.to_string(),
            inbox: &inbox.0.to_string(),
        }),
        ScheduleError::MultipleDeliveries { inbox, first, second } => locale.text(Message::MultipleDeliveries {
            inbox: &inbox.0.to_string(),
            first: &first.0.to_string(),
            second: &second.0.to_string(),
        }),
        ScheduleError::AmbiguousRank { inbox, first, second, rank } => locale.text(Message::AmbiguousRank {
            first: &first.0.to_string(),
            second: &second.0.to_string(),
            inbox: &inbox.0.to_string(),
            rank: &rank.to_string(),
        }),
    }
}

fn origin(source: ObservationSource, locale: Locale) -> String {
    match source {
        ObservationSource::PreBalance(account) => {
            locale.text(Message::BalanceSource { account: &account.0.to_string() })
        }
        ObservationSource::DeliveredMoney => locale.text(Message::DeliveredMoney),
        ObservationSource::External => locale.text(Message::ExternalSource),
        ObservationSource::Intervention => locale.text(Message::Intervention),
    }
}

fn payload(ty: EventType, locale: Locale) -> String {
    match ty {
        EventType::Claim => locale.text(Message::ClaimPayload),
        EventType::Money(currency) => locale.text(Message::MoneyPayload { currency: &format!("{currency:?}") }),
    }
}

fn instant(at: LogicalInstant) -> String {
    format!("{}#{}", at.second, at.batch)
}
