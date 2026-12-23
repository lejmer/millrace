use std::{error::Error, fmt};

use millrace_core::AccountId;
use millrace_execution_ir::SettlementPlan;
use millrace_symbols::Currency;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpeningError {
    Currency {
        expected: Currency,
        actual: Currency,
    },
    Missing(AccountId),
    Unexpected {
        expected: AccountId,
        actual: AccountId,
    },
    Extra(AccountId),
    Negative(AccountId),
}

impl fmt::Display for OpeningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid opening balances {self:?}")
    }
}
impl Error for OpeningError {}

/// One immutable experiment input bound to its exact plan. Runs copy only
/// the amounts and borrow the plan, so the input can be dropped after start.
#[derive(Debug)]
pub struct OpeningBalances<'plan> {
    plan: &'plan SettlementPlan,
    amounts: Box<[i64]>,
}

impl<'plan> OpeningBalances<'plan> {
    /// Supply exactly one row per account in stable ID order, in minor units.
    /// The schema is a single nonnegative cash column in the ledger currency.
    pub fn bind(
        plan: &'plan SettlementPlan,
        currency: Currency,
        rows: impl IntoIterator<Item = (AccountId, i64)>,
    ) -> Result<Self, OpeningError> {
        if currency != plan.currency() {
            return Err(OpeningError::Currency {
                expected: plan.currency(),
                actual: currency,
            });
        }
        let mut rows = rows.into_iter();
        let mut amounts = Vec::with_capacity(plan.accounts().len());
        for account in plan.accounts() {
            let (id, amount) = rows.next().ok_or(OpeningError::Missing(account.id))?;
            if id != account.id {
                return Err(OpeningError::Unexpected {
                    expected: account.id,
                    actual: id,
                });
            }
            if amount < 0 {
                return Err(OpeningError::Negative(id));
            }
            amounts.push(amount);
        }
        if let Some((id, _)) = rows.next() {
            return Err(OpeningError::Extra(id));
        }
        Ok(Self {
            plan,
            amounts: amounts.into_boxed_slice(),
        })
    }

    pub fn plan(&self) -> &'plan SettlementPlan {
        self.plan
    }

    pub fn allocated_bytes(&self) -> usize {
        size_of_val(&*self.amounts)
    }

    /// Checked opening cash in the plan's stable account order.
    pub fn balances(&self) -> &[i64] {
        &self.amounts
    }
}
