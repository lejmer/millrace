use super::*;
use millrace_accounting::market::Phase;
use millrace_markets::Status;
use millrace_symbols::market::Side;

pub fn snapshot(
    out: &mut impl Sink,
    run: &Run<'_>,
    units: &[String],
    scales: &[Option<u8>],
    account_paths: &[String],
) -> io::Result<()> {
    let p = run.plan();

    for (i, identity) in p.actor_ids.iter().enumerate() {
        let (name, key) = p.actor_info(i);

        row!(out, Actors, index(i), U64(identity.0), Text(name), key.map_or(Null, U64));
    }

    for (i, name) in units.iter().enumerate() {
        row!(
            out,
            Units,
            index(i),
            Text(name),
            scales.get(i).copied().flatten().map_or(Null, |x| U64(x.into()))
        );
    }

    for (i, a) in p.accounts.iter().enumerate() {
        let template = p.families.as_ref().map_or(i, |f| f.accounts.locate(i).0);

        row!(
            out,
            Accounts,
            index(i),
            index(a.owner),
            index(a.unit),
            I64(a.opening),
            account_paths.get(template).map_or(Null, |s| Text(s))
        );

        row!(
            out,
            Balances,
            index(i),
            I64(run.balances()[i]),
            run.available(i).map_or(Null, I64)
        );
    }

    for i in 0..p.route_ids.len() {
        let r = p.route(i);

        row!(
            out,
            Routes,
            index(i),
            U64(p.route_ids[i].0),
            Text(&r.name),
            index(r.source),
            index(r.recipient),
            Text(&r.event)
        );
    }

    for i in 0..p.state_len() {
        let (owner, s, initial) = p.state_info(i);

        typed!(out, States, initial, index(i), index(owner), Text(&s.name));
        typed!(out, FinalState, run.state()[i], index(i));
    }

    for (i, s) in p.processes.iter().enumerate() {
        row!(
            out,
            Processes,
            index(i),
            U64(s.key),
            index(s.owner),
            F64(s.initial),
            run.process(i).map_or(Null, F64)
        );
    }

    let resources = run.resources();

    for (i, s) in p.market.instruments.iter().enumerate() {
        row!(
            out,
            Instruments,
            index(i),
            index(s.asset),
            index(s.issuer),
            index(s.unit),
            I64(s.increment),
            I64(s.multiplier),
            I64(s.mark),
            I64(resources.marks[i]),
            I64(resources.supply[i])
        );
    }

    for (i, s) in p.market.positions.iter().enumerate() {
        row!(
            out,
            Positions,
            index(i),
            index(s.instrument),
            index(s.account),
            I64(s.opening),
            I64(resources.positions[i].units),
            I64(resources.positions[i].offered)
        );
    }

    for (i, s) in p.market.venues.iter().enumerate() {
        row!(
            out,
            Venues,
            index(i),
            index(s.operator),
            index(s.instrument),
            I64(s.lot),
            I64(s.tick),
            index(s.fee_account),
            I64(s.fee_per_lot),
            I64(s.collateral_per_lot),
            U64(s.settlement_delay),
            U64(s.disclosure_delay)
        );
    }

    for (i, t) in p.market.tickets.iter().enumerate() {
        let o = run.market().book.orders[i];

        let status = match o.status {
            Status::Unused => "unused",
            Status::Open => "open",
            Status::Cancelled => "cancelled",
            Status::Filled => "filled",
        };

        row!(
            out,
            Tickets,
            index(i),
            U64(t.key),
            index(t.venue),
            index(t.position),
            Text(match t.side {
                Side::Buy => "buy",
                Side::Sell => "sell",
            }),
            I64(o.remaining),
            I64(o.price),
            Text(status),
            U64(o.priority)
        );
    }

    for (i, q) in p.market.quotes.iter().enumerate() {
        row!(
            out,
            Quotes,
            index(i),
            index(q.dealer),
            index(q.base_account),
            index(q.terms_account),
            index(q.base),
            index(q.terms),
            I64(q.numerator),
            I64(q.denominator),
            I64(q.increment),
            U64(q.from),
            U64(q.until)
        );
    }

    if let Some(registers) = run.market().registers.as_deref() {
        let services = &p.market.institutions;

        for (i, m) in registers.members.iter().enumerate() {
            row!(
                out,
                Mandates,
                index(i),
                index(services.mandates[i].account),
                I64(m.generation),
                Bool(m.active)
            );
        }

        for (i, line) in registers.lines.iter().enumerate() {
            let d = services.desks[i];

            row!(
                out,
                Desks,
                index(i),
                index(d.lender),
                index(d.borrower),
                I64(d.ceiling),
                I64(line.issued),
                I64(line.outstanding)
            );

            for loan in &line.loans {
                row!(
                    out,
                    Loans,
                    index(i),
                    I64(loan.serial),
                    I64(loan.generation),
                    I64(loan.principal),
                    Bool(loan.defaulted)
                );
            }
        }

        for (i, counts) in registers.production.iter().enumerate() {
            let w = services.shops[i];

            row!(
                out,
                Shops,
                index(i),
                index(w.producer),
                index(w.worker),
                index(w.position),
                U64(counts.shifts),
                I64(counts.sold)
            );
        }
    }

    for (i, c) in p.claims.iter().enumerate() {
        let debt = resources.debts[i];

        let phase = match debt.phase {
            Phase::Undrawn => "undrawn",
            Phase::Active => "active",
            Phase::Defaulted => "defaulted",
            Phase::Closed => "closed",
            Phase::WrittenOff => "written_off",
        };

        row!(
            out,
            Claims,
            index(i),
            U64(c.key),
            index(c.from),
            index(c.to),
            I64(c.amount),
            Bool(c.loan),
            Bool(run.posted()[i]),
            I64(debt.balance),
            Text(phase)
        );
    }

    if out.selected(Table::Trades as usize) {
        for (i, trade) in run.trades()?.enumerate() {
            let t = trade?;

            row!(
                out,
                Trades,
                index(i),
                index(t.venue),
                index(t.buy),
                index(t.sell),
                I64(t.quantity),
                I64(t.price),
                I64(t.amount),
                I64(t.fee),
                I64(t.collateral),
                U64(t.filled.tick),
                U64(t.filled.batch),
                U64(t.due.tick),
                U64(t.due.batch),
                t.settled.map_or(Null, |v| U64(v.tick)),
                t.settled.map_or(Null, |v| U64(v.batch))
            );
        }
    }

    Ok(())
}
