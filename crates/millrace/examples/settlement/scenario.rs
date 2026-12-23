//! C7 cash, claim discharge, deadline check and delayed disclosure.
use std::error::Error;

use millrace::{
    AccountId, AccountIr, BinaryOperator, BytecodeBackend, ClaimId, ClaimIr, Column, ColumnData,
    ColumnId, Currency, DeliveryId, DeliveryIr, DeliveryPlan, EventPayload, EventType,
    ExpressionId, ExpressionIr, InboxId, InboxIr, InboxPolicy, InputId, InstanceId, LedgerIr,
    LogicalInstant, ModelBuilder, NoticeIr, OccurrenceId, OccurrenceIr, OpeningBalances, OperandIr,
    PreparedModel, QuantityType, RootId, Selection, SettlementRun, Target, Unit, compile_output,
    compile_settlement,
};

const LEDGER: InstanceId = InstanceId(1);
const CONTRACT: InstanceId = InstanceId(2);
const CHECKER: InstanceId = InstanceId(3);
const POLICY: InstanceId = InstanceId(4);
const SCHEDULER: InstanceId = InstanceId(5);
const BUYER: AccountId = AccountId(1);
const FUND: AccountId = AccountId(2);
const C7: ClaimId = ClaimId(7);
const REQUEST: InboxId = InboxId(1);
const DUE: InboxId = InboxId(2);
const NOTICE: InboxId = InboxId(3);
const CASH: InputId = InputId(1);
const AMOUNT: InputId = InputId(2);
const SHORTFALL: RootId = RootId(1);
const MONEY: EventType = EventType::Money(Currency::SEK);

pub const DEADLINE: u64 = 16 * 60 * 60;

fn sek(minor_units: i64) -> EventPayload {
    EventPayload::Money {
        currency: Currency::SEK,
        minor_units,
    }
}

fn amount(report: &DeliveryPlan) -> i64 {
    let EventPayload::Money {
        currency: Currency::SEK,
        minor_units,
    } = report.payload
    else {
        unreachable!("checked SEK inbox")
    };
    minor_units
}

pub struct Timing {
    pub settlement: LogicalInstant,
    pub check_batch: u32,
    pub notice: LogicalInstant,
}

fn build(timing: Timing) -> Result<ModelBuilder, Box<dyn Error>> {
    let mut model = ModelBuilder::new();
    for (id, recipient, source, payload, policy) in [
        (
            REQUEST,
            LEDGER,
            SCHEDULER,
            EventType::Claim,
            InboxPolicy::Collect,
        ),
        (DUE, CHECKER, CONTRACT, MONEY, InboxPolicy::Single),
        (
            NOTICE,
            POLICY,
            LEDGER,
            EventType::Claim,
            InboxPolicy::Collect,
        ),
    ] {
        model.declare_inbox(
            id,
            InboxIr {
                recipient,
                sources: [source].into(),
                payload,
                policy,
            },
        )?;
    }
    let mut ledger = LedgerIr::new(Currency::SEK, REQUEST);
    ledger.accounts.insert(
        BUYER,
        AccountIr {
            opening_minor: 8_000,
            reader: None,
        },
    );
    ledger.accounts.insert(
        FUND,
        AccountIr {
            opening_minor: 6_000,
            reader: Some(CHECKER),
        },
    );
    ledger.claims.insert(
        C7,
        ClaimIr {
            payer: BUYER,
            payee: FUND,
            amount_minor: 5_000,
            priority: None,
            notice: Some(NoticeIr {
                occurrence: OccurrenceId(4),
                delivery: DeliveryId(104),
                inbox: NOTICE,
                available: timing.notice,
            }),
        },
    );
    model.declare_ledger(ledger)?;
    let check = LogicalInstant {
        second: DEADLINE,
        batch: timing.check_batch,
    };
    for (id, source, at, payload, inbox) in [
        (
            2,
            SCHEDULER,
            timing.settlement,
            EventPayload::Claim(C7),
            REQUEST,
        ),
        (3, CONTRACT, check, sek(10_000), DUE),
    ] {
        let occurrence = OccurrenceId(id);
        model.declare_occurrence(
            occurrence,
            OccurrenceIr {
                source,
                at,
                payload,
            },
        )?;
        model.declare_delivery(
            DeliveryId(100 + id),
            DeliveryIr {
                occurrence,
                inbox,
                available: at,
                rank: None,
            },
        )?;
    }
    let money = QuantityType::integer(Unit::Money(Currency::SEK));
    model.bind_quantity_column(CASH, money)?;
    model.bind_quantity_column(AMOUNT, money)?;
    let zero = ExpressionId(1);
    let gap = ExpressionId(2);
    let result = ExpressionId(3);
    model.define_expression(zero, ExpressionIr::Zero(money))?;
    model.define_expression(
        gap,
        ExpressionIr::binary(
            BinaryOperator::Subtract,
            OperandIr::Input(AMOUNT),
            OperandIr::Input(CASH),
        ),
    )?;
    model.define_expression(
        result,
        ExpressionIr::binary(
            BinaryOperator::Max,
            OperandIr::Expression(zero),
            OperandIr::Expression(gap),
        ),
    )?;
    model.declare_output(SHORTFALL, result)?;
    Ok(model)
}

#[derive(Debug, Eq, PartialEq)]
pub struct Observation {
    pub shortfall_ore: i64,
    pub buyer_ore: i64,
    pub fund_ore: i64,
    pub outstanding_ore: i64,
    pub notice_at: LogicalInstant,
}

pub fn evaluate(timing: Timing) -> Result<Observation, Box<dyn Error>> {
    let model = build(timing)?;
    let plan = compile_settlement(model.as_ir())?;
    let expression = compile_output(model.as_ir(), SHORTFALL)?;
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: 1.try_into()?,
        },
    )
    .map_err(|e| format!("preparation failed {e:?}"))?;
    let ledger = model.as_ir().ledger.as_ref().ok_or("missing ledger")?;
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let mut queue = SettlementRun::new(&opening);
    let mut shortfall = None;
    let mut notice_at = None;
    while let Some(batch) = queue.stage_next(u64::MAX)? {
        if let Some(deadline) = batch.inbox(CHECKER, DUE).next() {
            let cash = batch.balance(CHECKER, FUND).ok_or("no balance access")?;
            let mut run = prepared
                .start(
                    vec![CHECKER],
                    [
                        (ColumnId(CASH.0), ColumnData::Integer(Box::new([cash]))),
                        (
                            ColumnId(AMOUNT.0),
                            ColumnData::Integer(Box::new([amount(&deadline)])),
                        ),
                    ],
                    1,
                )
                .map_err(|e| format!("binding failed {e:?}"))?;
            let result = run
                .activate(Selection::Dense { start: 0, count: 1 })
                .map_err(|e| format!("check failed {e:?}"))?;
            let Some(Column::Integer([gap])) = result.column(SHORTFALL) else {
                return Err("missing shortfall".into());
            };
            shortfall = Some(*gap);
        }
        let committed = batch.commit();
        if let Some(notice) = committed.inbox(POLICY, NOTICE).next() {
            notice_at = Some(notice.available);
        }
    }
    Ok(Observation {
        shortfall_ore: shortfall.ok_or("missing check")?,
        buyer_ore: queue.balance(LEDGER, BUYER).ok_or("missing buyer")?,
        fund_ore: queue.balance(LEDGER, FUND).ok_or("missing fund")?,
        outstanding_ore: queue.outstanding(C7).ok_or("missing C7")?,
        notice_at: notice_at.ok_or("missing notice")?,
    })
}
