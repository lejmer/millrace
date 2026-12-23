use super::journal::{Action, Commands};
use super::{CheckpointError, ReplayContext, ReplayRun, State};
use crate::{CommittedBatch, SettlementBatch};
use millrace_accounting::{LoanPosition, SettlementOutcome};
use millrace_backend::{Column, Selection};
use millrace_core::{AccountId, ColumnId, InstanceId, RootId};
use millrace_execution_ir::{DeliveryPlan, SettlementPlan};
use millrace_symbols::{LogicalInstant, ScalarValue};

/// Privileged trace. Only publications belonging to this commit appear.
pub struct TraceCommit<'a> {
    pub settlement: Option<SettlementBatch<'a>>,
    pub numerical: Option<&'a CommittedBatch>,
}

/// A private replay worker streams one logical commit at a time.
pub struct TraceCursor<'a, 'history> {
    state: State<'a>,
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
        Ok(Self {
            state: context.initial()?,
            commands,
            end,
            capacity: context.kernel.map_or(0, |k| k.capacity),
            rows: Vec::new(),
        })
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
        fn stage<'r, 'p>(
            settlement: &'r mut crate::SettlementRun<'p>,
        ) -> Result<crate::SettlementAttempt<'r, 'p>, CheckpointError> {
            settlement
                .stage_next(u64::MAX)
                .map_err(CheckpointError::Settlement)?
                .ok_or(CheckpointError::Format("missing batch"))
        }
        let (settlement, numerical) = match action {
            Action::End => return Ok(None),
            Action::Settlement => (Some(stage(&mut state.settlement)?.commit()), None),
            Action::Numerical { joint, dense } => {
                let selection = match dense {
                    Some((start, count)) => Selection::Dense { start, count },
                    None => Selection::Sparse(&self.rows),
                };
                let sim = state
                    .simulation
                    .as_mut()
                    .ok_or(CheckpointError::MissingKernel)?;
                if joint {
                    let (batch, result) = stage(&mut state.settlement)?
                        .stage_check(sim, selection)
                        .map_err(CheckpointError::Activation)?
                        .commit();
                    (Some(batch), Some(result))
                } else {
                    (
                        None,
                        Some(
                            sim.activate(selection)
                                .map_err(CheckpointError::Activation)?,
                        ),
                    )
                }
            }
        };
        if let Some(result) = numerical {
            self.commands.verify(result)?;
        }
        Ok(Some(TraceCommit {
            settlement,
            numerical,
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
    Notice(Option<DeliveryPlan>, Option<DeliveryPlan>),
    Request(Option<DeliveryPlan>, Option<DeliveryPlan>),
    Loan(
        Option<(DeliveryPlan, LoanPosition)>,
        Option<(DeliveryPlan, LoanPosition)>,
    ),
    Activation,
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

    /// Compare realised commits, independently of run IDs and intended
    /// changes to unused declarations or worker layout.
    pub fn first_divergence(
        &self,
        other: &Self,
    ) -> Result<Option<CommitDifference>, CheckpointError> {
        let mut a = self.trace()?;
        let mut b = other.trace()?;
        for commit in 1u64.. {
            let left = a.next_commit()?;
            let right = b.next_commit()?;
            let instant = |x: &TraceCommit<'_>| x.settlement.as_ref().map(SettlementBatch::instant);
            let left_at = left.as_ref().and_then(instant);
            let right_at = right.as_ref().and_then(instant);
            let mut difference = match (&left, &right) {
                (None, None) => return Ok(None),
                (Some(l), Some(r)) => {
                    let Some(diff) = compare(self.context, l, other.context, r) else {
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

fn compare(
    a: ReplayContext<'_>,
    left: &TraceCommit<'_>,
    b: ReplayContext<'_>,
    right: &TraceCommit<'_>,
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
            let mut p = payments(a.opening.plan(), l);
            let mut q = payments(b.opening.plan(), r);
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
            loop {
                let x = p.next();
                let y = q.next();
                // Changed rank alone need not change a decision.
                if x.map(realised) != y.map(realised) {
                    return Some(Difference::Payment(x, y));
                }
                if x.is_none() {
                    break;
                }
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
            let first = a.kernel.expect("numerical binding");
            let second = b.kernel.expect("numerical binding");
            let extra = second
                .columns
                .iter()
                .filter(|(id, _)| l.input(*id).is_none());
            for (id, _) in first.columns.iter().chain(extra) {
                if let Some((position, left, right)) =
                    column_change(l.input(*id), r.input(*id), shared)
                {
                    return Some(Difference::Input {
                        position,
                        column: *id,
                        left,
                        right,
                    });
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
