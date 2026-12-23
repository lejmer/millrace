//! M2.1 timing fixture. The ledger reports are external inputs until
//! M2.2 owns the postings. A claim reference alone never credits cash.
use std::error::Error;

use millrace::{
    BinaryOperator, BytecodeBackend, ClaimId, Column, ColumnData, ColumnId, Currency, DeliveryId,
    DeliveryIr, DeliveryPlan, EventPayload, EventQueue, EventType, ExpressionId, ExpressionIr,
    InboxId, InboxIr, InboxPolicy, InputId, InstanceId, LogicalInstant, ModelBuilder, OccurrenceId,
    OccurrenceIr, OperandIr, PreparedModel, QuantityType, RootId, Selection, Target, Unit,
    compile_output, compile_schedule,
};

const LEDGER: InstanceId = InstanceId(1);
const CONTRACT: InstanceId = InstanceId(2);
const CHECKER: InstanceId = InstanceId(3);
const POLICY: InstanceId = InstanceId(4);
const BALANCE: InboxId = InboxId(1);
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
    for (id, recipient, source, payload) in [
        (BALANCE, CHECKER, LEDGER, MONEY),
        (DUE, CHECKER, CONTRACT, MONEY),
        (NOTICE, POLICY, LEDGER, EventType::Claim),
    ] {
        model.declare_inbox(
            id,
            InboxIr {
                recipient,
                sources: [source].into(),
                payload,
                policy: InboxPolicy::Single,
            },
        )?;
    }
    let start = LogicalInstant {
        second: 0,
        batch: 0,
    };
    let check = LogicalInstant {
        second: DEADLINE,
        batch: timing.check_batch,
    };
    let posted = timing.settlement;
    for (id, source, at, payload, inbox, available) in [
        (1, LEDGER, start, sek(6_000), BALANCE, start),
        (2, LEDGER, posted, sek(11_000), BALANCE, posted),
        (3, CONTRACT, check, sek(10_000), DUE, check),
        (
            4,
            LEDGER,
            posted,
            EventPayload::Claim(ClaimId(7)),
            NOTICE,
            timing.notice,
        ),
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
                available,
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
    pub notice_at: LogicalInstant,
}

pub fn evaluate(timing: Timing) -> Result<Observation, Box<dyn Error>> {
    let model = build(timing)?;
    let schedule = compile_schedule(model.as_ir())?;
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
    let mut queue = EventQueue::new(&schedule);
    let mut shortfall = None;
    while queue.pending() != 0 {
        // A posting in the same batch is absent from the pre-batch ledger.
        let balance = queue.inbox(CHECKER, BALANCE).next_back();
        let batch = queue.stage_next(u64::MAX).expect("pending batch");
        if let [deadline] = batch.inbox(CHECKER, DUE) {
            let cash = amount(balance.ok_or("no previous ledger balance")?);
            let mut run = prepared
                .start(
                    vec![CHECKER],
                    [
                        (ColumnId(CASH.0), ColumnData::Integer(Box::new([cash]))),
                        (
                            ColumnId(AMOUNT.0),
                            ColumnData::Integer(Box::new([amount(deadline)])),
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
        batch.commit();
    }
    let notice = queue.inbox(POLICY, NOTICE).next().ok_or("missing notice")?;
    Ok(Observation {
        shortfall_ore: shortfall.ok_or("missing check")?,
        notice_at: notice.available,
    })
}
