use super::{Changes, Endpoint, Fault, Ledger, Line, Loan, Receipt, Registers};

/// The only legal mutations are consumption of a prefix, a partial
/// transition at its boundary and issuance at the back.
pub(super) struct Edit {
    retire: usize,
    front: Option<Loan>,
    issue: Option<Loan>,
    pub(super) outstanding: i64,
}

impl Edit {
    pub(super) fn apply(self, line: &mut Line) {
        line.loans.drain(..self.retire);

        if let Some(front) = self.front {
            line.loans[0] = front;
        }

        if let Some(loan) = self.issue {
            line.issued = loan.serial;
            line.loans.push_back(loan);
        }

        line.outstanding = self.outstanding;
    }
}

impl Changes {
    pub fn credit(
        &mut self,
        l: &mut Ledger<'_>,
        r: &Registers,
        mut result: Receipt,
        mut emit: impl FnMut(Receipt),
    ) -> Result<(), Fault> {
        use Endpoint::*;

        let i = result.endpoint.index();
        let p = &l.plan.market.institutions;
        let desk = p.desks[i as usize];
        let borrower = p.mandates[desk.borrower as usize].account;
        let line = &r.lines[i as usize];
        let generation = result.generation;

        let mut edit = Edit {
            retire: 0,
            front: None,
            issue: None,
            outstanding: line.outstanding,
        };

        let amount = result.amount;

        let mut refuse = || {
            emit(result);

            Ok(())
        };

        if self.lines.contains_key(&i) {
            return Err(Fault::Conflict);
        }

        if matches!(result.endpoint, Borrow(_) | Refinance(_) | RepayAvailable(_)) {
            if !self.active(r, desk.borrower, generation) {
                return refuse();
            }

            l.authorize(borrower)?;
            l.authorize(desk.lender)?;
        }

        match result.endpoint {
            Borrow(_) | Refinance(_) => {
                let principal = if matches!(result.endpoint, Borrow(_)) {
                    if amount <= 0 {
                        return Err(Fault::Balance);
                    }

                    if amount > desk.ceiling - line.outstanding || l.free(desk.lender) < amount {
                        return refuse();
                    }

                    if line.loans.len() >= desk.capacity as usize {
                        return Err(Fault::Exhausted);
                    }

                    l.tx.pay(desk.lender, borrower, amount)?;
                    edit.outstanding += amount;

                    amount
                } else {
                    let Some(old) = line.loans.front() else {
                        return refuse();
                    };

                    if old.generation != generation || old.serial != result.serial || old.defaulted {
                        return refuse();
                    }

                    edit.retire = 1;

                    old.principal
                };

                let serial = line.issued.checked_add(1).ok_or(Fault::Exhausted)?;

                edit.issue = Some(Loan { serial, generation, principal, defaulted: false });
                result.serial = serial;
                result.amount = principal;
            }
            RepayAvailable(_) => {
                if amount < 0 {
                    return Err(Fault::Balance);
                }

                let mut available = (l.free(borrower) - amount).max(0);

                if line.loans.front().is_some_and(|x| x.generation != generation || x.defaulted) {
                    return refuse();
                }

                result.amount = 0;

                for loan in &line.loans {
                    if available == 0 || loan.generation != generation || loan.defaulted {
                        break;
                    }

                    let payment = available.min(loan.principal);

                    available -= payment;
                    edit.outstanding -= payment;

                    if payment == loan.principal {
                        edit.retire += 1;
                    } else {
                        edit.front = Some(Loan { principal: loan.principal - payment, ..*loan });
                    }

                    emit(Receipt {
                        accepted: true,
                        serial: loan.serial,
                        amount: payment,
                        ..result
                    });
                }

                let paid = line.outstanding - edit.outstanding;

                if paid > 0 {
                    l.tx.pay(borrower, desk.lender, paid)?;
                    self.lines.insert(i, edit);

                    return Ok(());
                }
            }
            Default(_) | WriteOff(_) | Recover(_) => {
                // The original contract grants collection authority to the
                // lender, even after the signing mandate has been revoked.
                let Some(&loan) = line.loans.front() else {
                    return refuse();
                };

                if loan.generation != generation
                    || loan.serial != result.serial
                    || matches!(result.endpoint, Default(_)) == loan.defaulted
                {
                    return refuse();
                }

                if matches!(result.endpoint, Default(_)) {
                    edit.front = Some(Loan { defaulted: true, ..loan });
                } else {
                    if matches!(result.endpoint, Recover(_)) {
                        if amount <= 0 {
                            return Err(Fault::Balance);
                        }

                        if amount > loan.principal || amount > l.free(borrower) {
                            return refuse();
                        }

                        l.tx.pay(borrower, desk.lender, amount)?;
                    } else {
                        result.amount = loan.principal;
                    }

                    edit.outstanding -= result.amount;

                    if result.amount == loan.principal {
                        edit.retire = 1;
                    } else {
                        edit.front = Some(Loan { principal: loan.principal - result.amount, ..loan });
                    }
                }
            }
            _ => return Err(Fault::Type),
        }

        self.lines.insert(i, edit);
        result.accepted = true;
        emit(result);

        Ok(())
    }
}
