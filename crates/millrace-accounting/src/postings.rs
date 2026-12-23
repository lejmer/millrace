use millrace_core::AccountId;
use millrace_execution_ir::{AccountPlan, AccountSlot, SettlementPlan};

use crate::PostingError;

/// Dense account slots are already group keys. Only use a direct index
/// when its capacity is bounded by the maximum simultaneous payment work.
pub(crate) enum WriteSet {
    Sorted(Vec<(AccountSlot, i64)>),
    Grouped {
        positions: Box<[u32]>,
        active: Vec<AccountSlot>,
        amounts: Vec<i128>,
    },
}

impl WriteSet {
    pub(crate) fn new(plan: &SettlementPlan) -> Self {
        let accounts = plan.accounts().len();
        let width = plan.max_payments() + plan.max_advances();
        if width > 1 && accounts <= width + 1 {
            Self::Grouped {
                positions: vec![0; accounts].into_boxed_slice(),
                active: Vec::with_capacity(accounts),
                amounts: Vec::with_capacity(accounts),
            }
        } else {
            Self::Sorted(Vec::with_capacity(2 * width))
        }
    }

    #[inline]
    pub(crate) fn clear(&mut self) {
        match self {
            Self::Sorted(rows) => rows.clear(),
            Self::Grouped {
                active, amounts, ..
            } => {
                active.clear();
                amounts.clear();
            }
        }
    }

    #[inline]
    pub(crate) fn transfer(&mut self, payer: AccountSlot, payee: AccountSlot, amount: i64) {
        match self {
            Self::Sorted(rows) => {
                rows.push((payer, -amount));
                rows.push((payee, amount));
            }
            Self::Grouped {
                positions,
                active,
                amounts,
            } => {
                for (slot, delta) in [(payer, -amount), (payee, amount)] {
                    let position = &mut positions[slot.index()];
                    let index = *position as usize;
                    // The reverse check invalidates stale positions even after
                    // a failed or forgotten attempt. No population reset.
                    if active.get(index) == Some(&slot) {
                        amounts[index] += i128::from(delta);
                    } else {
                        // At most one entry per validated u32 account slot.
                        *position = active.len() as u32;
                        active.push(slot);
                        amounts.push(i128::from(delta));
                    }
                }
            }
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Sorted(rows) => rows.len(),
            Self::Grouped { active, .. } => active.len(),
        }
    }

    /// Convert signed deltas to checked replacement balances in place.
    pub(crate) fn reconcile(
        &mut self,
        accounts: &[AccountPlan],
        balances: &[i64],
    ) -> Result<(), PostingError> {
        let mut net = 0_i128;
        match self {
            Self::Sorted(rows) => {
                // A single transfer has distinct endpoints. No grouping is
                // necessary, but retain the canonical first-error order.
                if let [a, b] = rows.as_mut_slice()
                    && a.0 != b.0
                {
                    if a.0 > b.0 {
                        std::mem::swap(a, b);
                    }
                    let net = i128::from(a.1) + i128::from(b.1);
                    for (slot, delta) in [a, b] {
                        let total = i128::from(balances[slot.index()]) + i128::from(*delta);
                        *delta = checked_balance(total, accounts[slot.index()].id)?;
                    }
                    if net != 0 {
                        return Err(PostingError::Unbalanced);
                    }
                    return Ok(());
                }
                rows.sort_unstable_by_key(|&(slot, _)| slot);
                let mut read = 0;
                let mut write = 0;
                while read < rows.len() {
                    let slot = rows[read].0;
                    let mut delta = 0_i128;
                    while read < rows.len() && rows[read].0 == slot {
                        delta += i128::from(rows[read].1);
                        read += 1;
                    }
                    net += delta;
                    let total = i128::from(balances[slot.index()]) + delta;
                    rows[write] = (slot, checked_balance(total, accounts[slot.index()].id)?);
                    write += 1;
                }
                rows.truncate(write);
            }
            Self::Grouped {
                active, amounts, ..
            } => {
                // Preserve the sorted path's first error in stable account
                // order, independent of the order in which payers touched it.
                let mut invalid = None;
                for (&slot, amount) in active.iter().zip(amounts) {
                    net += *amount;
                    *amount += i128::from(balances[slot.index()]);
                    if !(0..=i128::from(i64::MAX)).contains(amount)
                        && invalid.is_none_or(|(first, _)| slot < first)
                    {
                        invalid = Some((slot, *amount));
                    }
                }
                if let Some((slot, total)) = invalid {
                    checked_balance(total, accounts[slot.index()].id)?;
                }
            }
        }
        if net != 0 {
            return Err(PostingError::Unbalanced);
        }
        Ok(())
    }

    #[inline]
    pub(crate) fn publish(&self, balances: &mut [i64]) {
        match self {
            Self::Sorted(rows) => {
                for &(slot, balance) in rows {
                    balances[slot.index()] = balance;
                }
            }
            Self::Grouped {
                active, amounts, ..
            } => {
                for (&slot, &balance) in active.iter().zip(amounts) {
                    // Every replacement was checked before publication.
                    balances[slot.index()] = balance as i64;
                }
            }
        }
    }
}

fn checked_balance(total: i128, id: AccountId) -> Result<i64, PostingError> {
    if total < 0 {
        return Err(PostingError::NegativeBalance(id));
    }
    i64::try_from(total).map_err(|_| PostingError::BalanceOverflow(id))
}

#[cfg(test)]
mod tests {
    use super::WriteSet;
    use crate::PostingError;
    use millrace_core::AccountId;
    use millrace_execution_ir::{AccountPlan, AccountSlot};

    #[test]
    fn one_active_pair_ignores_stale_positions_and_unrelated_balances() {
        let a = AccountSlot::new(0).unwrap();
        let b = AccountSlot::new(4095).unwrap();
        let mut writes = WriteSet::Grouped {
            positions: vec![0; 4096].into_boxed_slice(),
            active: Vec::with_capacity(2),
            amounts: Vec::with_capacity(2),
        };
        writes.transfer(a, b, 1);
        writes.clear();
        // Both reverse links now point at reused or vacant positions.
        writes.transfer(b, a, 2);
        writes.transfer(a, b, 1);
        let WriteSet::Grouped {
            active, amounts, ..
        } = &writes
        else {
            unreachable!()
        };
        assert_eq!(active, &[b, a]);
        assert_eq!(amounts, &[-1, 1]);
        let accounts: Vec<_> = (0..4096)
            .map(|id| AccountPlan {
                id: AccountId(id),
                reader: None,
            })
            .collect();
        let mut balances = vec![1; accounts.len()];
        writes.reconcile(&accounts, &balances).unwrap();
        writes.publish(&mut balances);
        assert_eq!((balances[0], balances[4095]), (2, 0));
        assert!(balances[1..4095].iter().all(|&balance| balance == 1));
    }

    #[test]
    fn both_layouts_reject_unbalanced_or_negative_writes_before_publication() {
        let slot = AccountSlot::new(0).unwrap();
        let accounts = [AccountPlan {
            id: AccountId(42),
            reader: None,
        }];
        for (delta, error) in [
            (1, PostingError::Unbalanced),
            (-1, PostingError::NegativeBalance(AccountId(42))),
        ] {
            let sorted = WriteSet::Sorted(vec![(slot, delta)]);
            let grouped = WriteSet::Grouped {
                positions: vec![0].into_boxed_slice(),
                active: vec![slot],
                amounts: vec![i128::from(delta)],
            };
            for mut writes in [sorted, grouped] {
                assert_eq!(writes.reconcile(&accounts, &[0]), Err(error));
            }
        }
    }
}
