use super::scenario::{
    self, AMOUNT, C7, CASH, CHECKER, DEADLINE, FUND, POLICY, SHORTFALL, Timing, sek,
};
use millrace::{
    AccountId, AccountIr, AdvanceIr, BytecodeBackend, ClaimId, Column, ColumnData, ColumnId,
    Currency, DeliveryId, DeliveryIr, EventType, InboxId, InboxIr, InboxPolicy, InstanceId,
    LogicalInstant, ModelIr, NumericalBinding, OccurrenceId, OccurrenceIr, OpeningBalances,
    PreparedModel, ReplayContext, ReplayRevision, ReplayRun, Target, compile_output,
    compile_settlement,
};
use std::error::Error;

pub const LENDER: InstanceId = InstanceId(6);
pub const RESERVE: AccountId = AccountId(3);
pub const DEBT: ClaimId = ClaimId(8);
pub const TRIGGER: InboxId = InboxId(4);
pub const OFFER: InboxId = InboxId(5);
pub const DRAW: InboxId = InboxId(6);
pub const START: u64 = DEADLINE - 120;

pub fn at(second: u64, batch: u32) -> LogicalInstant {
    LogicalInstant { second, batch }
}

pub fn build(delay_seconds: u64, check_batch: u32) -> Result<ModelIr, Box<dyn Error>> {
    let mut model = scenario::build(Timing {
        settlement: at(DEADLINE + 60, 0),
        check_batch,
        notice: at(DEADLINE + 120, 0),
    })?;
    for (id, recipient, source) in [
        (TRIGGER, LENDER, LENDER),
        (OFFER, POLICY, LENDER),
        (DRAW, LENDER, POLICY),
    ] {
        model.declare_inbox(
            id,
            InboxIr {
                recipient,
                sources: [source].into(),
                payload: EventType::Money(Currency::SEK),
                policy: InboxPolicy::Collect,
            },
        )?;
    }
    // One external offer occurrence, immediately visible to its issuer.
    // The policy receives its own use only after the contractual delay.
    let offer = OccurrenceId(5);
    model.declare_occurrence(
        offer,
        OccurrenceIr {
            source: LENDER,
            at: at(START, 0),
            payload: sek(4000),
        },
    )?;
    for (id, inbox, second) in [
        (105, TRIGGER, START),
        (
            106,
            OFFER,
            START
                .checked_add(delay_seconds)
                .ok_or("offer delay overflow")?,
        ),
    ] {
        model.declare_delivery(
            DeliveryId(id),
            DeliveryIr {
                occurrence: offer,
                inbox,
                available: at(second, 0),
                rank: None,
            },
        )?;
    }
    let mut ir = model.into_ir();
    let ledger = ir.ledger.as_mut().expect("C7 ledger");
    ledger.accounts.insert(
        RESERVE,
        AccountIr {
            opening_minor: 10_000,
            reader: Some(LENDER),
        },
    );
    ledger.advances.insert(
        DEBT,
        AdvanceIr {
            lender: RESERVE,
            borrower: FUND,
            offer: DeliveryId(106),
            unless_notified: C7,
            request: OccurrenceId(6),
            delivery: DeliveryId(107),
            inbox: DRAW,
        },
    );
    Ok(ir)
}

pub fn experiment<T>(
    ir: &ModelIr,
    width: usize,
    work: impl FnOnce(ReplayContext<'_>) -> Result<T, Box<dyn Error>>,
) -> Result<T, Box<dyn Error>> {
    let plan = compile_settlement(ir)?;
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let expression = compile_output(ir, SHORTFALL)?;
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: width.try_into()?,
        },
    )
    .map_err(|e| format!("VM preparation failed {e:?}"))?;
    let columns = [CASH, AMOUNT].map(|id| (ColumnId(id.0), ColumnData::Integer(Box::new([0]))));
    work(ReplayContext::new(
        ReplayRevision {
            model: 24,
            calendar: 1,
            data: 1,
        },
        &opening,
        Some(NumericalBinding {
            model: &prepared,
            instances: &[CHECKER],
            columns: &columns,
            capacity: 1,
        }),
    ))
}

pub fn shortfall(run: &ReplayRun<'_>) -> Option<i64> {
    let Column::Integer([gap]) = run.simulation()?.latest()?.column(SHORTFALL)? else {
        return None;
    };
    Some(*gap)
}
