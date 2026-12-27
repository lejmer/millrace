use super::{
    Command, Decision, Delivery, Endpoint, Fault, Ledger, MarketPlan, Notice, Payload, State, Status, Trade, Trial,
    open,
};
use millrace_accounting::institutions::Receipt;
use millrace_symbols::{dynamics::Value, institutions::OrderBook};

fn operand(d: &Delivery, index: usize) -> Result<i64, Fault> {
    match d.fields.get(index) {
        Some(
            Value::Int(n)
            | Value::Money { minor: n, .. }
            | Value::Price { minor: n, .. }
            | Value::Shares { units: n, .. },
        ) => Ok(n),
        Some(Value::Bool(b)) => Ok(i64::from(b)),
        _ => Err(Fault::Type),
    }
}

impl Trial {
    pub(super) fn invoke(
        &mut self,
        l: &mut Ledger<'_>,
        old: &State,
        d: &Delivery,
        c: Command,
        endpoint: Endpoint,
        rank: u32,
    ) -> Result<(), Fault> {
        use Endpoint::*;

        let registers = old.registers.as_deref().ok_or(Fault::Missing)?;
        let changes = self.services.get_or_insert_default();
        let mut result = Receipt::request(endpoint, operand(d, 0)?);
        let i = endpoint.index();

        changes.admit(&l.plan.market.institutions, endpoint, rank)?;

        match endpoint {
            Enter(_) | Exit(_) | Replace(_) => {
                result = changes.membership(l, registers, result)?;

                if result.accepted
                    && let Some(tickets) = l.plan.market.institutions.mandates[i as usize].tickets
                {
                    for ticket in tickets {
                        let order = self.book.get(&old.book, ticket);

                        if order.status == Status::Open {
                            self.resize(l, old, ticket, 0, order.price)?;
                            self.record(d.at, c, Decision::Withdrawal { ticket, accepted: true });
                        }
                    }
                }
            }
            Hire(_) | Purchase(_) => {
                result.quantity = operand(d, 1)?;

                let mut limit = 0;

                if matches!(endpoint, Purchase(_)) {
                    limit = operand(d, 2)?;
                }

                result = changes.goods(l, registers, result, limit)?;
            }
            ReplacePair(_) | Ioc(_) => {
                if changes.active(registers, i, result.generation) {
                    self.order_request(l, old, d, c, &mut result)?;
                }
            }
            Borrow(_) | RepayAvailable(_) | Refinance(_) | Default(_) | Recover(_) | WriteOff(_) => {
                if matches!(endpoint, Borrow(_) | RepayAvailable(_)) {
                    result.amount = operand(d, 1)?;
                } else {
                    result.serial = operand(d, 1)?;

                    if matches!(endpoint, Recover(_)) {
                        result.amount = operand(d, 2)?;
                    }
                }

                return changes.credit(l, registers, result, |receipt| {
                    self.events.push(crate::Event {
                        at: d.at,
                        delivery: c.delivery,
                        site: c.site,
                        decision: Decision::Institution(receipt),
                    });
                });
            }
        }

        self.record(d.at, c, Decision::Institution(result));

        Ok(())
    }

    fn order_request(
        &mut self,
        l: &mut Ledger<'_>,
        old: &State,
        d: &Delivery,
        c: Command,
        result: &mut Receipt,
    ) -> Result<(), Fault> {
        let p = &l.plan.market;
        let member = p.institutions.mandates[result.endpoint.index() as usize];

        let [buy, sell] = member.tickets.ok_or(Fault::Access)?;

        let ticket = p.tickets[buy as usize];
        let v = &p.venues[ticket.venue as usize];

        l.authorize(member.account)?;

        if !open(v, d.at.tick) {
            return Ok(());
        }

        let aligned = |n: i64| n > 0 && n % v.lot == 0;
        let price = |n: i64| n > 0 && n % v.tick == 0;

        if matches!(result.endpoint, Endpoint::ReplacePair(_)) {
            let bid = operand(d, 1)?;
            let ask = operand(d, 2)?;
            let n = operand(d, 3)?;

            result.quantity = n;

            if !aligned(n) || !price(bid) || !price(ask) || bid >= ask {
                return Ok(());
            }

            let b = self.book.get(&old.book, buy);
            let a = self.book.get(&old.book, sell);
            let amount = n.checked_mul(bid).ok_or(Fault::Balance)?;

            if amount - b.remaining.checked_mul(b.price).ok_or(Fault::Balance)? > l.free(member.account)
                || n - a.remaining > l.tx.journal.uncommitted(l.resources, ticket.position)
            {
                return Ok(());
            }

            // Admission of both legs precedes any priority or hold change.
            for (id, limit) in [(buy, bid), (sell, ask)] {
                let amend = self.book.get(&old.book, id).status == Status::Open;

                if self.resize(l, old, id, n, limit)?.is_some() {
                    return Err(Fault::Invariant);
                }

                self.record(
                    d.at,
                    c,
                    Decision::Order {
                        ticket: id,
                        quantity: n,
                        limit,
                        amend,
                        refusal: None,
                    },
                );
            }

            self.cross(l, old, d.at, c, ticket.venue, None)?;
        } else {
            let id = if operand(d, 1)? == 1 {
                buy
            } else {
                sell
            };

            let n = operand(d, 2)?;
            let limit = operand(d, 3)?;

            result.quantity = n;

            if !aligned(n) || !price(limit) || self.book.get(&old.book, id).status == Status::Open {
                return Ok(());
            }

            let refusal = self.resize(l, old, id, n, limit)?;

            self.record(
                d.at,
                c,
                Decision::Order {
                    ticket: id,
                    quantity: n,
                    limit,
                    amend: false,
                    refusal,
                },
            );

            if refusal.is_some() {
                return Ok(());
            }

            self.cross(l, old, d.at, c, ticket.venue, None)?;

            if self.book.get(&old.book, id).status == Status::Open {
                self.resize(l, old, id, 0, limit)?;
                self.record(d.at, c, Decision::Withdrawal { ticket: id, accepted: true });
            }
        }

        result.accepted = true;

        Ok(())
    }

    pub(super) fn print(
        &mut self,
        p: &MarketPlan,
        book: &OrderBook,
        c: Command,
        id: usize,
        t: Trade,
        rank: u32,
    ) -> Result<(), Fault> {
        let instrument = p.instruments[p.venues[t.venue as usize].instrument as usize];

        for &(route, delay) in &book.tape {
            self.notices.push(Notice {
                delivery: c.delivery,
                site: c.site,
                route,
                precedence: Some(rank),
                at: t.filled.after(delay).ok_or(Fault::InvalidTime)?,
                cause: [
                    p.tickets[t.buy as usize].key,
                    p.tickets[t.sell as usize].key,
                    t.filled.tick,
                    id as u64,
                ],
                fields: Payload::from_slice(&[
                    Value::Int(id as i64),
                    Value::Price {
                        unit: instrument.unit,
                        asset: instrument.asset,
                        minor: t.price,
                    },
                    Value::Shares { asset: instrument.asset, units: t.quantity },
                ]),
            });
        }

        Ok(())
    }
}
