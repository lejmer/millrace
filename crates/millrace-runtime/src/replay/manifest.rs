//! Format v1 compatibility checks. Use logical fields and explicit tags.
//! These checksums detect accidental mismatches, not hostile modification.
use super::{NumericalBinding, State};
use millrace_accounting::OpeningBalances;
use millrace_backend::Column;
use millrace_execution_ir::{
    AdvanceGuardPlan, DeliveryPlan, MoneyReadPlan, PlanOperand, PlanOperation,
};
use millrace_expression_ir::BinaryOperator;
use millrace_symbols::{
    BindingSource, Currency, EventPayload, InputAccess, LogicalInstant, NumberDomain, ScalarValue,
    Unit, ValueType,
};

pub(super) struct Stamp(u64);

impl Stamp {
    pub fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    pub fn finish(self) -> u64 {
        self.0
    }
    pub fn word(&mut self, n: u64) {
        self.0 = (self.0 ^ n).wrapping_mul(0x100000001b3).rotate_left(17);
    }
    fn instant(&mut self, t: LogicalInstant) {
        self.word(t.second);
        self.word(t.batch.into());
    }
    fn currency(&mut self, c: Currency) {
        self.word(match c {
            Currency::SEK => 1,
            Currency::EUR => 2,
        });
    }
    fn delivery(&mut self, d: &DeliveryPlan) {
        self.word(d.id.0);
        self.word(d.occurrence.0);
        self.word(d.source.0);
        self.instant(d.occurred);
        self.word(d.recipient.0);
        self.word(d.inbox.0);
        self.instant(d.available);
        self.word(d.rank.map_or(u64::MAX, u64::from));
        match d.payload {
            EventPayload::Claim(c) => {
                self.word(1);
                self.word(c.0);
            }
            EventPayload::Money {
                currency,
                minor_units,
            } => {
                self.word(2);
                self.currency(currency);
                self.word(minor_units as u64);
            }
        }
    }
    fn ty(&mut self, ty: ValueType) {
        let ValueType::Quantity(q) = ty else {
            self.word(0);
            return;
        };
        self.word(match q.domain {
            NumberDomain::Integer => 1,
            NumberDomain::Rational => 2,
        });
        match q.unit {
            Unit::Scalar => self.word(1),
            Unit::Money(c) => {
                self.word(2);
                self.currency(c);
            }
            Unit::Price(c, id) => {
                self.word(3);
                self.currency(c);
                self.word(id.0);
            }
            Unit::SharesPerLot(id) => {
                self.word(4);
                self.word(id.0);
            }
            Unit::CostPerLot(c, id) => {
                self.word(5);
                self.currency(c);
                self.word(id.0);
            }
            Unit::Lots(id) => {
                self.word(6);
                self.word(id.0);
            }
            Unit::Shares(id) => {
                self.word(7);
                self.word(id.0);
            }
        }
    }
    fn column(&mut self, values: Column<'_>) {
        match values {
            Column::Boolean(v) => {
                self.word(1);
                for &x in v {
                    self.word(x.into());
                }
            }
            Column::Integer(v) => {
                self.word(2);
                for &x in v {
                    self.word(x as u64);
                }
            }
            Column::Rational(v) => {
                self.word(3);
                for x in v {
                    self.word(x.numerator() as u64);
                    self.word(x.denominator() as u64);
                }
            }
        }
    }
}

pub(super) fn stamps(
    opening: &OpeningBalances<'_>,
    kernel: Option<NumericalBinding<'_>>,
) -> [u64; 3] {
    let mut s = Stamp::new();
    let mut data = Stamp::new();
    let plan = opening.plan();
    s.currency(plan.currency());
    s.word(plan.owner().0);
    s.word(plan.accounts().len() as u64);
    for (a, &cash) in plan.accounts().iter().zip(opening.balances()) {
        s.word(a.id.0);
        s.word(a.reader.is_some().into());
        if let Some(reader) = a.reader {
            s.word(plan.tables().readers[reader.index()].0);
        }
        data.word(cash as u64);
    }
    s.word(plan.claims().len() as u64);
    for c in plan.claims() {
        s.word(c.id.0);
        s.word(plan.accounts()[c.payer.index()].id.0);
        s.word(plan.accounts()[c.payee.index()].id.0);
        s.word(c.amount_minor as u64);
        s.word(c.priority.map_or(u64::MAX, u64::from));
        s.word(c.notice.is_some().into());
        if let Some(slot) = c.notice {
            let route = &plan.tables().notices[slot.index()];
            s.word(route.delivery.0);
            s.word(route.occurrence.0);
            s.word(route.recipient.0);
            s.word(route.inbox.0);
            s.instant(route.available());
        }
    }
    let deliveries = plan.schedule().deliveries();
    s.word(deliveries.len() as u64);
    for d in deliveries {
        s.delivery(d);
    }
    s.word(plan.requests().len() as u64);
    for request in plan.requests() {
        s.word(deliveries[request.delivery.index()].id.0);
    }
    // Preserve the v1 stamp for calendars without conditional draws.
    if !plan.advances().is_empty() {
        s.word(plan.advances().len() as u64);
        for rule in plan.advances() {
            s.word(rule.debt.0);
            s.word(plan.accounts()[rule.lender.index()].id.0);
            s.word(plan.accounts()[rule.borrower.index()].id.0);
            match rule.guard {
                AdvanceGuardPlan::Notice { route, disclosed } => {
                    let claim = plan.tables().notices[route.index()].claim;
                    s.word(1);
                    s.word(plan.claims()[claim.index()].id.0);
                    s.word(disclosed.into());
                }
                AdvanceGuardPlan::Greater { left, right } => {
                    s.word(2);
                    for source in [left, right] {
                        match source {
                            MoneyReadPlan::DeliveredMoney => s.word(1),
                            MoneyReadPlan::PreBalance(slot) => {
                                s.word(2);
                                s.word(plan.accounts()[slot.index()].id.0);
                            }
                        }
                    }
                }
            }
            s.word(deliveries[rule.offer.index()].id.0);
            s.delivery(&rule.request_delivery(plan));
        }
    }
    let mut code = Stamp::new();
    code.word(kernel.is_some().into());
    if let Some(k) = kernel {
        numerical(&mut code, k);
        data.word(k.capacity as u64);
        data.word(k.instances.len() as u64);
        for id in k.instances {
            data.word(id.0);
        }
        data.word(k.columns.len() as u64);
        for (id, col) in k.columns {
            data.word(id.0);
            data.word(col.len() as u64);
            data.column(col.values());
        }
    }
    [s.finish(), code.finish(), data.finish()]
}

fn numerical(s: &mut Stamp, k: NumericalBinding<'_>) {
    let p = k.model.plan();
    s.word(p.inputs().len() as u64);
    for input in p.inputs() {
        s.word(input.id.0);
        s.ty(input.binding.ty);
        s.word(match input.binding.access {
            InputAccess::Readable => 0,
            InputAccess::Restricted => 1,
        });
        s.word(input.assumption.is_some().into());
        if let Some(a) = input.assumption {
            s.word(a.id.0);
            s.word(a.revision.into());
        }
        match input.binding.source {
            BindingSource::Column(id) => {
                s.word(1);
                s.word(id.0);
            }
            BindingSource::Fixed(ScalarValue::Boolean(v)) => {
                s.word(2);
                s.word(v.into());
            }
            BindingSource::Fixed(ScalarValue::Integer(v)) => {
                s.word(3);
                s.word(v as u64);
            }
            BindingSource::Fixed(ScalarValue::Ratio {
                numerator,
                denominator,
            }) => {
                s.word(4);
                s.word(numerator as u64);
                s.word(denominator as u64);
            }
        }
    }
    let operand = |s: &mut Stamp, x| match x {
        PlanOperand::Input(slot) => {
            s.word(1);
            s.word(p.inputs()[slot.index()].id.0);
        }
        PlanOperand::Result(step) => {
            s.word(2);
            s.word(p.steps()[step.index()].source.0);
        }
    };
    if let Some(check) = p.check() {
        use millrace_symbols::ObservationSource;
        // Outside the valid step count range. Keep ordinary v1 plans stable.
        s.word(u64::MAX);
        s.word(check.reader.0);
        s.word(check.inbox.0);
        s.word(check.sender.0);
        s.currency(check.currency);
        s.word(check.reads.len() as u64);
        for read in &check.reads {
            s.word(p.inputs()[read.input.index()].id.0);
            match read.source {
                ObservationSource::PreBalance(id) => {
                    s.word(1);
                    s.word(id.0);
                }
                ObservationSource::DeliveredMoney => s.word(2),
                ObservationSource::External => s.word(3),
                ObservationSource::Intervention => s.word(4),
            }
        }
    }
    if !p.requirements().is_empty() {
        use millrace_execution_ir::RequirementCondition;
        use millrace_expression_ir::Comparison;
        // Outside the step count range. Leave existing manifests unchanged.
        s.word(u64::MAX - 1);
        s.word(p.requirements().len() as u64);
        for r in p.requirements() {
            s.word(p.outputs()[r.output].root.0);
            s.word(r.reference.id.0);
            s.word(r.reference.revision.into());
            s.word(r.static_only.into());
            match r.condition {
                RequirementCondition::Shared(first) => {
                    s.word(4);
                    s.word(first as u64);
                }
                RequirementCondition::Inactive => s.word(1),
                RequirementCondition::Proven => s.word(2),
                RequirementCondition::Check {
                    guard,
                    left,
                    op,
                    right,
                } => {
                    s.word(3);
                    if let Some(g) = guard {
                        operand(s, g);
                    } else {
                        s.word(0);
                    }
                    operand(s, left);
                    s.word(match op {
                        Comparison::Equal => 1,
                        Comparison::Less => 2,
                        Comparison::AtMost => 3,
                        Comparison::Greater => 4,
                        Comparison::AtLeast => 5,
                    });
                    if let Some(b) = right {
                        operand(s, b);
                    } else {
                        s.word(0);
                    }
                }
            }
        }
    }
    s.word(p.steps().len() as u64);
    for step in p.steps() {
        s.word(step.source.0);
        s.ty(step.ty);
        match step.operation {
            PlanOperation::Zero(q) => {
                s.word(1);
                s.ty(q.into());
            }
            PlanOperation::One => s.word(2),
            PlanOperation::Binary { op, left, right } => {
                s.word(3);
                s.word(match op {
                    BinaryOperator::Add => 1,
                    BinaryOperator::Subtract => 2,
                    BinaryOperator::Multiply => 3,
                    BinaryOperator::Divide => 4,
                    BinaryOperator::Max => 5,
                    BinaryOperator::Greater => 6,
                });
                operand(s, left);
                operand(s, right);
            }
            PlanOperation::Floor(v) => {
                s.word(4);
                operand(s, v);
            }
            PlanOperation::Branch {
                guard,
                when_true,
                when_false,
            } => {
                s.word(5);
                operand(s, guard);
                operand(s, when_true);
                operand(s, when_false);
            }
        }
    }
    s.word(p.outputs().len() as u64);
    for output in p.outputs() {
        s.word(output.root.0);
        s.word(p.steps()[output.step.index()].source.0);
    }
}

/// Scan once per explicit capture or restore, never per payment.
pub(super) fn receipt(state: &State<'_>) -> u64 {
    let run = &state.settlement;
    let mut s = Stamp::new();
    s.word(run.external.sequence());
    s.word(run.external.pending() as u64);
    s.word(run.pending() as u64);
    if let Some(t) = run.next_instant() {
        s.instant(t);
    }
    for &balance in run.ledger.balances() {
        s.word(balance as u64);
    }
    for paid in run.ledger.successful_deliveries() {
        s.word(paid.is_some().into());
        if let Some(id) = paid {
            s.word(id.0);
        }
    }
    for principal in run.ledger.principals() {
        s.word(principal as u64);
    }
    for request in run.pending_draws() {
        s.delivery(&request);
    }
    if let Some(batch) = run.latest() {
        for (request, _) in batch.draws() {
            s.delivery(&request);
        }
        s.instant(batch.instant());
        for delivery in batch.delivered_notices() {
            s.delivery(&delivery);
        }
        for outcome in batch.outcomes() {
            s.word(outcome.delivery.0);
            s.word(match outcome.status {
                millrace_accounting::SettlementStatus::Paid => 1,
                millrace_accounting::SettlementStatus::InsufficientFunds => 2,
                millrace_accounting::SettlementStatus::DuplicateRequest => 3,
                millrace_accounting::SettlementStatus::AlreadySettled => 4,
            });
        }
    }
    s.finish()
}
