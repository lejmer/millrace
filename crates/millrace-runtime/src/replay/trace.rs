use super::journal::{Action, Commands};
use super::{CheckpointError, ReplayContext, ReplayRun, State, observation};
use crate::{CommittedBatch, SettlementBatch};
use millrace_accounting::{LoanPosition, SettlementOutcome, SettlementStatus};
use millrace_backend::{Column, Selection};
use millrace_core::{AccountId, ColumnId, InboxId, InstanceId, RootId};
use millrace_execution_ir::{DeliveryPlan, ExecutionPlan, SettlementPlan};
use millrace_symbols::{LogicalInstant, ScalarValue};

/// Privileged trace. Only publications belonging to this commit appear.
pub struct TraceCommit<'a> {
    pub settlement: Option<SettlementBatch<'a>>,
    pub numerical: Option<&'a CommittedBatch>,
    /// Resolve input slots and origins against this activation's plan.
    pub plan: Option<&'a ExecutionPlan>,
}

/// A private replay worker streams one logical commit at a time.
pub struct TraceCursor<'a, 'history> {
    state: State<'a>,
    plan: Option<&'a ExecutionPlan>,
    commands: Commands<'history>,
    end: u64,
    capacity: usize,
    rows: Vec<usize>,
}

impl<'a, 'history> TraceCursor<'a, 'history> {
    pub(super) fn new(
        context: ReplayContext<'a>,
        commands: Commands<'history>,
        end: u64,
    ) -> Result<Self, CheckpointError> {
        Ok(Self::from_state(context, context.initial()?, commands, end))
    }

    pub(super) fn from_state(
        context: ReplayContext<'a>,
        state: State<'a>,
        commands: Commands<'history>,
        end: u64,
    ) -> Self {
        Self {
            state,
            plan: context.kernel.map(|k| k.model.plan()),
            commands,
            end,
            capacity: context.kernel.map_or(0, |k| k.capacity),
            rows: Vec::new(),
        }
    }
    pub(super) fn into_state(self) -> State<'a> {
        self.state
    }

    pub fn next_commit(&mut self) -> Result<Option<TraceCommit<'_>>, CheckpointError> {
        let state = &mut self.state;
        let seq = state.settlement.sequence();
        let action = self.commands.action(
            seq,
            self.end,
            &mut state.simulation,
            self.capacity,
            &mut self.rows,
        )?;
        let selection = |dense: Option<(usize, usize)>| match dense {
            Some((start, count)) => Selection::Dense { start, count },
            None => Selection::Sparse(&self.rows),
        };
        let (settlement, numerical) = match action {
            Action::End => return Ok(None),
            Action::Numerical {
                joint: false,
                dense,
            } => {
                let sim = state
                    .simulation
                    .as_mut()
                    .ok_or(CheckpointError::MissingKernel)?;
                let result = sim
                    .activate(selection(dense))
                    .map_err(CheckpointError::Activation)?;
                state.independent += 1;
                (None, Some(result))
            }
            Action::Settlement | Action::Numerical { joint: true, .. } => {
                let attempt = state
                    .settlement
                    .stage_next(u64::MAX)
                    .map_err(CheckpointError::Settlement)?
                    .ok_or(CheckpointError::Format("missing batch"))?;
                let check = self.plan.and_then(ExecutionPlan::check);
                if let Action::Numerical { dense, .. } = action {
                    let sim = state
                        .simulation
                        .as_mut()
                        .ok_or(CheckpointError::MissingKernel)?;
                    let selection = selection(dense);
                    let (batch, result) = if let Some(check) = check {
                        let amount = observation::require_trigger(&attempt, check, selection)?;
                        observation::publish(attempt, sim, amount)?
                    } else {
                        attempt
                            .stage_check(sim, selection)
                            .map_err(CheckpointError::Activation)?
                            .commit()
                    };
                    (Some(batch), Some(result))
                } else {
                    if check.is_some_and(|c| attempt.trigger(c).is_some()) {
                        return Err(CheckpointError::MissingActivation);
                    }
                    (Some(attempt.commit()), None)
                }
            }
        };
        if let Some(result) = numerical {
            self.commands.verify(result)?;
        }
        Ok(Some(TraceCommit {
            settlement,
            numerical,
            plan: numerical.and(self.plan),
        }))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PaymentDecision {
    pub outcome: SettlementOutcome,
    pub payer: AccountId,
    pub payee: AccountId,
    pub amount_minor: i64,
    pub priority: Option<u32>,
    pub opening_cash: i64,
    pub payer_after: i64,
    pub payee_after: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Difference {
    End {
        left_ended: bool,
    },
    Settlement,
    External(Option<DeliveryPlan>, Option<DeliveryPlan>),
    Payment(Option<PaymentDecision>, Option<PaymentDecision>),
    /// Recipient delivery, after any delay.
    Notice(Option<DeliveryPlan>, Option<DeliveryPlan>),
    /// Privileged creation at payment, possibly before either delivery.
    NoticeIssued(Option<DeliveryPlan>, Option<DeliveryPlan>),
    Request(Option<DeliveryPlan>, Option<DeliveryPlan>),
    Loan(
        Option<(DeliveryPlan, LoanPosition)>,
        Option<(DeliveryPlan, LoanPosition)>,
    ),
    Activation,
    Observation,
    Roots {
        left: Option<RootId>,
        right: Option<RootId>,
    },
    Instance {
        position: usize,
        left: Option<InstanceId>,
        right: Option<InstanceId>,
    },
    Input {
        position: usize,
        column: ColumnId,
        left: Option<ScalarValue>,
        right: Option<ScalarValue>,
    },
    Output {
        position: usize,
        root: RootId,
        left: Option<ScalarValue>,
        right: Option<ScalarValue>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitDifference {
    /// One-based position in the combined trace, including independent activations.
    pub commit: u64,
    pub left_at: Option<LogicalInstant>,
    pub right_at: Option<LogicalInstant>,
    pub difference: Difference,
}

fn payments<'a>(
    plan: &'a SettlementPlan,
    batch: &'a SettlementBatch<'a>,
) -> impl Iterator<Item = PaymentDecision> + 'a {
    let balances = batch.ledger.balances();
    batch
        .outcomes()
        .zip(batch.ledger.committed_requests())
        .map(move |(outcome, request)| {
            let claim = &plan.claims()[request.claim.index()];
            PaymentDecision {
                outcome,
                payer: plan.accounts()[claim.payer.index()].id,
                payee: plan.accounts()[claim.payee.index()].id,
                amount_minor: claim.amount_minor,
                priority: claim.priority,
                opening_cash: 0,
                payer_after: balances[claim.payer.index()],
                payee_after: balances[claim.payee.index()],
            }
        })
}

impl ReplayRun<'_> {
    pub fn trace(&self) -> Result<TraceCursor<'_, '_>, CheckpointError> {
        TraceCursor::new(
            self.context,
            Commands::new(self.journal.parts()),
            self.settlement().sequence(),
        )
    }

    /// Replay only on the first mismatch to recover pre-state without
    /// retaining a copy of every touched account in the normal trace.
    fn prestate(
        &self,
        commit: u64,
        decision: &mut Option<PaymentDecision>,
    ) -> Result<(), CheckpointError> {
        if let Some(d) = decision {
            let mut cursor = self.trace()?;
            for _ in 1..commit {
                cursor.next_commit()?;
            }
            let owner = self.context.opening.plan().owner();
            d.opening_cash = cursor
                .state
                .settlement
                .balance(owner, d.payer)
                .expect("validated payer");
        }
        Ok(())
    }

    /// Host inspection for one authenticated reader. Align only visible
    /// messages, so a hidden commit cannot shift or date a difference.
    pub fn first_inbox_divergence(
        &self,
        other: &Self,
        reader: InstanceId,
        inbox: InboxId,
    ) -> Result<Option<InboxDifference>, CheckpointError> {
        let mut a = self.trace()?;
        let mut b = other.trace()?;
        loop {
            let left = a.next_inbox(reader, inbox)?;
            let right = b.next_inbox(reader, inbox)?;
            if left.is_none() && right.is_none() {
                return Ok(None);
            }
            if let Some((left, right)) =
                first_change(left.into_iter().flatten(), right.into_iter().flatten())
            {
                return Ok(Some(InboxDifference { left, right }));
            }
        }
    }

    /// Compare realised commits, independently of run IDs and intended
    /// changes to unused declarations or worker layout.
    pub fn first_divergence(
        &self,
        other: &Self,
    ) -> Result<Option<CommitDifference>, CheckpointError> {
        self.compare_from(other, self.trace()?, other.trace()?, 0)
    }

    pub(super) fn compare_from(
        &self,
        other: &Self,
        mut a: TraceCursor<'_, '_>,
        mut b: TraceCursor<'_, '_>,
        prefix: u64,
    ) -> Result<Option<CommitDifference>, CheckpointError> {
        let same_origins = same_origins(a.plan, b.plan);
        let x = self.context.opening.plan();
        let y = other.context.opening.plan();
        let check_routes =
            !std::ptr::eq(x, y) && (x.notice_capacity() != 0 || y.notice_capacity() != 0);
        for commit in prefix + 1.. {
            let left = a.next_commit()?;
            let right = b.next_commit()?;
            let instant = |x: &TraceCommit<'_>| x.settlement.as_ref().map(SettlementBatch::instant);
            let left_at = left.as_ref().and_then(instant);
            let right_at = right.as_ref().and_then(instant);
            let mut difference = match (&left, &right) {
                (None, None) => return Ok(None),
                (Some(l), Some(r)) => {
                    let Some(diff) = compare(x, l, y, r, same_origins, check_routes) else {
                        continue;
                    };
                    diff
                }
                _ => Difference::End {
                    left_ended: left.is_none(),
                },
            };
            if let Difference::Payment(x, y) = &mut difference {
                self.prestate(commit, x)?;
                other.prestate(commit, y)?;
            }
            return Ok(Some(CommitDifference {
                commit,
                left_at,
                right_at,
                difference,
            }));
        }
        unreachable!("finite calendar and journal")
    }
}

/// No global commit index, pending references or private ledger facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InboxDifference {
    pub left: Option<DeliveryPlan>,
    pub right: Option<DeliveryPlan>,
}

impl TraceCursor<'_, '_> {
    fn next_inbox(
        &mut self,
        reader: InstanceId,
        inbox: InboxId,
    ) -> Result<Option<crate::SettlementInbox<'_>>, CheckpointError> {
        while let Some(commit) = self.next_commit()? {
            if commit
                .settlement
                .is_some_and(|batch| !batch.inbox(reader, inbox).is_empty())
            {
                return Ok(Some(self.state.settlement.recipient(reader).inbox(inbox)));
            }
        }
        Ok(None)
    }
}

fn first_change<T: PartialEq>(
    mut a: impl Iterator<Item = T>,
    mut b: impl Iterator<Item = T>,
) -> Option<(Option<T>, Option<T>)> {
    loop {
        let pair = (a.next(), b.next());
        if pair.0 != pair.1 {
            return Some(pair);
        }
        pair.0.as_ref()?;
    }
}

// Resolve once per pair. Plan-local account positions can differ even
// when both checks observe the same stable economic identities.
fn same_origins(left: Option<&ExecutionPlan>, right: Option<&ExecutionPlan>) -> bool {
    let (Some(x), Some(y)) = (left, right) else {
        return true;
    };
    x.same_observations(y)
}

fn compare(
    a: &SettlementPlan,
    left: &TraceCommit<'_>,
    b: &SettlementPlan,
    right: &TraceCommit<'_>,
    same_origins: bool,
    check_routes: bool,
) -> Option<Difference> {
    match (&left.settlement, &right.settlement) {
        (Some(l), Some(r)) => {
            if let Some((x, y)) = first_change(
                l.external_deliveries().iter().copied(),
                r.external_deliveries().iter().copied(),
            ) {
                return Some(Difference::External(x, y));
            }
            if let Some((x, y)) = first_change(l.delivered_notices(), r.delivered_notices()) {
                return Some(Difference::Notice(x, y));
            }
            if let Some((x, y)) = first_change(l.issued_draws(), r.issued_draws()) {
                return Some(Difference::Request(x, y));
            }
            if let Some((x, y)) = first_change(l.draws(), r.draws()) {
                return Some(Difference::Loan(x, y));
            }
            if l.instant() != r.instant() {
                return Some(Difference::Settlement);
            }
            let mut p = payments(a, l);
            let mut q = payments(b, r);
            let realised = |d: PaymentDecision| {
                (
                    d.outcome,
                    d.payer,
                    d.payee,
                    d.amount_minor,
                    d.payer_after,
                    d.payee_after,
                )
            };
            let mut index = 0;
            loop {
                let x = p.next();
                let y = q.next();
                // Changed rank alone need not change a decision.
                if x.map(realised) != y.map(realised) {
                    return Some(Difference::Payment(x, y));
                }
                let Some(payment) = x else { break };
                // Match by the paid use before comparing its route. A missing
                // route cannot shift a later issuance onto a different claim.
                if check_routes && payment.outcome.status == SettlementStatus::Paid {
                    let left = l.issued_notice(&l.ledger.committed_requests()[index]);
                    let right = r.issued_notice(&r.ledger.committed_requests()[index]);
                    if left != right {
                        return Some(Difference::NoticeIssued(left, right));
                    }
                }
                index += 1;
            }
        }
        (None, None) => {}
        _ => return Some(Difference::Settlement),
    }
    match (left.numerical, right.numerical) {
        (None, None) => None,
        (Some(l), Some(r)) => {
            let shared = l.instances().len().min(r.instances().len());
            for i in 0..shared {
                if l.instances()[i] != r.instances()[i] {
                    return Some(instance(i, l, r));
                }
            }
            if l.instances().len() != r.instances().len() {
                return Some(instance(shared, l, r));
            }
            if !same_origins {
                return Some(Difference::Observation);
            }
            // Compare each frozen column once, including derived inputs absent
            // from the host binding. Matching schemas need no ID lookups.
            if shared != 0 {
                let mut x = l.inputs();
                let mut y = r.inputs();
                loop {
                    let (id, left, right) = match (x.next(), y.next()) {
                        (None, None) => break,
                        (Some((id, u)), Some((other, v))) if id == other => (id, Some(u), Some(v)),
                        (Some((id, u)), Some((other, _))) if id < other => (id, Some(u), None),
                        (_, Some((id, v))) => (id, None, Some(v)),
                        (Some((id, u)), None) => (id, Some(u), None),
                    };
                    if let Some((position, left, right)) = column_change(left, right, shared) {
                        return Some(Difference::Input {
                            position,
                            column: id,
                            left,
                            right,
                        });
                    }
                }
            }
            let mut x = l.columns();
            let mut y = r.columns();
            loop {
                match (x.next(), y.next()) {
                    (None, None) => return None,
                    (Some((root, u)), Some((other, v))) if root == other => {
                        if let Some((position, left, right)) =
                            column_change(Some(u), Some(v), shared)
                        {
                            return Some(Difference::Output {
                                position,
                                root,
                                left,
                                right,
                            });
                        }
                    }
                    (left, right) => {
                        return Some(Difference::Roots {
                            left: left.map(|p| p.0),
                            right: right.map(|p| p.0),
                        });
                    }
                }
            }
        }
        _ => Some(Difference::Activation),
    }
}

fn instance(position: usize, l: &CommittedBatch, r: &CommittedBatch) -> Difference {
    Difference::Instance {
        position,
        left: l.instances().get(position).copied(),
        right: r.instances().get(position).copied(),
    }
}

fn column_change(
    l: Option<Column<'_>>,
    r: Option<Column<'_>>,
    count: usize,
) -> Option<(usize, Option<ScalarValue>, Option<ScalarValue>)> {
    for i in 0..count {
        let read = |column: Column<'_>| match column {
            Column::Boolean(v) => ScalarValue::Boolean(v[i]),
            Column::Integer(v) => ScalarValue::Integer(v[i]),
            Column::Rational(v) => ScalarValue::Ratio {
                numerator: v[i].numerator(),
                denominator: v[i].denominator(),
            },
        };
        let x = l.map(read);
        let y = r.map(read);
        if x != y {
            return Some((i, x, y));
        }
    }
    None
}
