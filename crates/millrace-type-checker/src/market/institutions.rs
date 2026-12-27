//! Validate each provider instance once, then check every request route
//! against its own source, consumer and concrete storage units.
use super::{BTreeSet, EffectIr, Fault, Kind, MarketOpIr, RouteIr, ScenarioIr, get, price, require};
use millrace_symbols::{institutions::Endpoint, market::Side};

pub(super) fn validate(s: &ScenarioIr, notices: &mut BTreeSet<u32>) -> Result<(), Fault> {
    let m = &s.market;
    let services = &m.institutions;
    let mut books = BTreeSet::new();
    let mut keys = BTreeSet::new();

    for b in &services.books {
        let v = get(&m.venues, b.venue)?;
        let i = get(&m.instruments, v.instrument)?;

        require(
            books.insert(b.venue)
                && keys.insert(b.lottery)
                && v.fee_per_lot == 0
                && v.collateral_per_lot == 0
                && v.auction.is_none()
                && i.multiplier == 1,
            Fault::Incompatible,
        )?;

        for &(route, _) in &b.tape {
            let r = get(&s.routes, route)?;

            require(
                notices.insert(route)
                    && r.source == v.operator
                    && r.ordered
                    && r.fields == [Kind::Int, price(i), Kind::Shares(i.asset)],
                Fault::Access,
            )?;
        }
    }

    let mut owners = BTreeSet::new();
    let mut tickets = BTreeSet::new();

    for member in &services.mandates {
        get(&s.accounts, member.account)?;
        require(owners.insert(member.account), Fault::Duplicate)?;

        if let Some([bid, ask]) = member.tickets {
            let a = get(&m.tickets, bid)?;
            let z = get(&m.tickets, ask)?;

            require(
                a.side == Side::Buy
                    && z.side == Side::Sell
                    && a.venue == z.venue
                    && books.contains(&a.venue)
                    && a.position == z.position
                    && get(&m.positions, a.position)?.account == member.account
                    && tickets.insert(bid)
                    && tickets.insert(ask),
                Fault::Access,
            )?;
        }
    }

    for (id, t) in m.tickets.iter().enumerate() {
        require(!books.contains(&t.venue) || tickets.contains(&(id as u32)), Fault::Access)?;
    }

    let mut borrowers = BTreeSet::new();

    for d in &services.desks {
        let a = get(&s.accounts, d.lender)?;
        let b = get(&s.accounts, get(&services.mandates, d.borrower)?.account)?;

        require(
            a.owner != b.owner
                && a.unit == b.unit
                && d.ceiling >= 0
                && d.capacity > 0
                && borrowers.insert((d.lender, d.borrower)),
            Fault::ContractState,
        )?;
    }

    let mut workers = BTreeSet::new();

    for w in &services.shops {
        let p = get(&m.positions, w.position)?;
        let i = get(&m.instruments, p.instrument)?;
        let firm = get(&s.accounts, p.account)?;
        let worker = get(&s.accounts, w.worker)?;

        require(
            get(&services.mandates, w.producer)?.account == p.account
                && i.issuer == firm.owner
                && worker.owner != firm.owner
                && worker.unit == i.unit
                && workers.insert(worker.owner)
                && w.wage > 0
                && w.product > 0
                && w.product % i.increment == 0
                && w.price > 0
                && w.period > 0,
            Fault::Instrument,
        )?;
    }

    Ok(())
}

pub(super) fn check(s: &ScenarioIr, r: &RouteIr, endpoint: Endpoint) -> Result<(), Fault> {
    use Endpoint::*;
    use Kind::{Bool, Int, Money, Shares};

    let m = &s.market;
    let services = &m.institutions;
    let member = |i| get(&services.mandates, i);
    let account = |i| get(&s.accounts, i);
    let owner = |i| account(member(i)?.account).map(|a| a.owner);
    let i = endpoint.index();

    // A command has exactly one consumer. A copied action must never
    // spend a second time on the same delivery.
    require(
        r.actions
            .iter()
            .filter(|a| matches!(a.effect, EffectIr::Market(MarketOpIr::Invoke { .. })))
            .count()
            == 1,
        Fault::Duplicate,
    )?;

    let fields = |k: &[Kind]| require(r.fields == k, Fault::Type);
    let parties = |a, b| require((r.source, r.recipient) == (a, b), Fault::Access);

    match endpoint {
        Enter(_) | Exit(_) | Replace(_) => {
            parties(owner(i)?, owner(i)?)?;

            fields(&[Int])
        }
        Borrow(_) | RepayAvailable(_) | Refinance(_) | Default(_) | Recover(_) | WriteOff(_) => {
            let d = get(&services.desks, i)?;
            let bank = account(d.lender)?;

            if matches!(endpoint, Refinance(_)) {
                parties(owner(d.borrower)?, bank.owner)?;

                fields(&[Int, Int])
            } else if matches!(endpoint, Borrow(_) | RepayAvailable(_)) {
                parties(owner(d.borrower)?, bank.owner)?;

                fields(&[Int, Money(bank.unit)])
            } else {
                parties(bank.owner, bank.owner)?;

                if matches!(endpoint, Recover(_)) {
                    fields(&[Int, Int, Money(bank.unit)])
                } else {
                    fields(&[Int, Int])
                }
            }
        }
        Hire(_) | Purchase(_) => {
            let shop = get(&services.shops, i)?;
            let firm = owner(shop.producer)?;

            if matches!(endpoint, Hire(_)) {
                parties(firm, firm)?;

                let instrument = get(&m.instruments, get(&m.positions, shop.position)?.instrument)?;

                fields(&[Int, Shares(instrument.asset)])
            } else {
                let instrument = get(&m.instruments, get(&m.positions, shop.position)?.instrument)?;

                parties(account(shop.worker)?.owner, firm)?;

                fields(&[Int, Shares(instrument.asset), price(instrument)])
            }
        }
        ReplacePair(_) | Ioc(_) => {
            let [ticket, _] = member(i)?.tickets.ok_or(Fault::Access)?;

            let venue = get(&m.venues, get(&m.tickets, ticket)?.venue)?;
            let instrument = get(&m.instruments, venue.instrument)?;

            parties(owner(i)?, venue.operator)?;

            let p = price(instrument);

            if matches!(endpoint, Ioc(_)) {
                fields(&[Int, Bool, Shares(instrument.asset), p])
            } else {
                fields(&[Int, p, p, Shares(instrument.asset)])
            }
        }
    }
}
