use crate::{Command, Decision, Notice, State, Trade, Trial};
use millrace_accounting::market::Ledger;
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::market::MarketPlan;
use millrace_symbols::{
    dynamics::{Payload, Time, Value},
    market::Netting,
};

#[derive(Default)]
pub(super) struct Net {
    debit: i128,
    credit: i128,
    held: i64,
}

impl Net {
    fn reserve(&self, rule: Netting) -> i128 {
        match rule {
            Netting::Gross => self.debit,
            Netting::Multilateral => (self.debit - self.credit).max(0),
        }
    }
}

impl Trial {
    pub(super) fn notify(
        &mut self,
        p: &MarketPlan,
        at: Time,
        c: Command,
        id: usize,
        t: Trade,
        settlement: Option<bool>,
    ) -> Result<(), Fault> {
        let v = &p.venues[t.venue as usize];
        let unit = p.instruments[v.instrument as usize].unit;

        for (ticket, minor) in [(t.buy, -(t.amount + t.fee)), (t.sell, t.amount)] {
            let pos = p.positions[p.tickets[ticket as usize].position as usize];

            let (route, delay) = if settlement.is_some() {
                (pos.report, v.disclosure_delay)
            } else {
                (pos.fill, 0)
            };

            if let Some(route) = route {
                let fields = Payload::from_slice(&[
                    Value::Int(id as i64),
                    Value::Bool(settlement.unwrap_or(true)),
                    Value::Money { unit, minor },
                ]);

                self.notices.push(Notice {
                    delivery: c.delivery,
                    site: c.site,
                    precedence: None,
                    cause: [
                        p.tickets[t.buy as usize].key,
                        p.tickets[t.sell as usize].key,
                        t.filled.tick,
                        u64::from(t.filled.batch),
                    ],
                    route,
                    at: at.after(delay).ok_or(Fault::InvalidTime)?,
                    fields,
                });
            }
        }

        Ok(())
    }

    /// Due trades form an atomic clearing set. A failed set leaves every
    /// claim and its collateral intact for an explicit funding response.
    pub(super) fn clear_due(
        &mut self,
        l: &mut Ledger<'_>,
        old: &State,
        at: Time,
        c: Command,
        venue: u32,
    ) -> Result<(), Fault> {
        let p = &l.plan.market;
        let v = &p.venues[venue as usize];
        let account = |id: u32| p.positions[p.tickets[id as usize].position as usize].account;

        self.net.clear();
        self.participants.clear();

        let mut end = old.cursor[venue as usize];

        for (_, t) in old.unsettled(venue).take_while(|(_, t)| t.due <= at) {
            for a in [account(t.buy), account(t.sell), v.fee_account] {
                if let std::collections::hash_map::Entry::Vacant(slot) = self.net.entry(a) {
                    self.participants.push(a);
                    slot.insert(Net::default());
                }
            }

            let buyer = self.net.entry(account(t.buy)).or_default();

            buyer.debit += i128::from(t.amount + t.fee);
            buyer.held = buyer.held.checked_add(t.collateral).ok_or(Fault::Balance)?;
            self.net.entry(account(t.sell)).or_default().credit += i128::from(t.amount);
            self.net.entry(v.fee_account).or_default().credit += i128::from(t.fee);
            end += 1;
        }

        let mut funded = true;

        for i in 0..self.participants.len() {
            let a = self.participants[i];
            let n = &self.net[&a];

            // The committed trade is an irrevocable settlement instruction.
            // New rights require live grants at matching, including both fees and title.

            let reserve = n.reserve(v.netting);

            if reserve > 0 && !self.debits.insert(a) {
                return Err(Fault::Conflict);
            }

            let gap = reserve - i128::from(l.free(a)) - i128::from(n.held);

            if gap > 0 {
                funded = false;

                self.record(
                    at,
                    c,
                    Decision::Shortfall {
                        venue,
                        account: a,
                        missing: i64::try_from(gap).map_err(|_| Fault::Balance)?,
                    },
                );
            }
        }

        if funded {
            for (&a, n) in &self.net {
                l.tx.journal.hold(l.resources, a, -n.held)?;

                l.tx.post(
                    a,
                    n.credit - n.debit,
                    i64::try_from(n.reserve(v.netting)).map_err(|_| Fault::Balance)?,
                )?;
            }

            self.cleared.insert(venue as usize, end);
        }

        for (id, t) in old.unsettled(venue).take_while(|(_, t)| t.due <= at) {
            self.record(
                at,
                c,
                if funded {
                    Decision::Settled(id)
                } else {
                    Decision::Deferred(id)
                },
            );

            self.notify(p, at, c, id, *t, Some(funded))?;
        }

        Ok(())
    }
}
