//! Resolve provider bindings on named links once. The result is ordinary
//! ScenarioIr, checked by the same economic validator as a Rust installation.
use super::{EffectIr, Fault, Map, SourceSpan};
use millrace_expression_ir::market::MarketOpIr;
use millrace_model_ir::dynamics::{RouteIr, ScenarioIr};
use millrace_symbols::{
    dynamics::CancellationRule,
    institutions::{CreditDesk, Endpoint, Mandate, OrderBook, Workshop},
    market::{Instrument, Netting, Position, Side, Ticket, Venue},
};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Services {
    assets: Map<String, Asset>,
    custody: Map<String, Holding>,
    books: Map<String, Exchange>,
    desks: Map<String, Credit>,
    shops: Map<String, Shop>,
    commands: Map<String, Command>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    issuer: String,
    currency: String,
    mark: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Holding {
    account: String,
    asset: String,
    opening: i64,
    book: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    operator: String,
    asset: String,
    lottery: u64,
    sessions: Vec<(u64, u64)>,
    settlement_delay: u64,
    #[serde(default)]
    tape: Map<String, u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Credit {
    lender: String,
    borrower: String,
    ceiling: i64,
    capacity: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shop {
    position: String,
    worker: String,
    wage: i64,
    product: i64,
    price: i64,
    period: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    operation: Operation,
    #[serde(default)]
    rank: u32,
}

#[derive(Serialize, Deserialize)]
enum Operation {
    Borrow(String),
    RepayAvailable(String),
    Refinance(String),
    Default(String),
    Recover(String),
    WriteOff(String),
    Hire(String),
    Purchase(String),
    ReplacePair(String),
    Ioc(String),
}

fn lookup(map: &Map<String, u32>, name: &str) -> Result<u32, Fault> {
    map.get(name).copied().ok_or(Fault::Missing)
}

fn index(n: usize) -> Result<u32, Fault> {
    u32::try_from(n).map_err(|_| Fault::Exhausted)
}

impl Services {
    pub(super) fn install(
        self,
        s: &mut ScenarioIr,
        units: &[String],
        accounts: &Map<String, u32>,
        routes: &Map<String, u32>,
        commands: &Map<String, (u32, SourceSpan)>,
    ) -> Result<Names, Fault> {
        let account = |name: &str| lookup(accounts, name);
        let unit = |name: &str| units.iter().position(|u| u == name).ok_or(Fault::Missing).and_then(index);
        let m = &mut s.market;
        let mut assets = Map::new();
        let mut books = Map::new();
        let mut positions = Map::new();
        let mut members = Map::new();
        let mut desks = Map::new();
        let mut shops = Map::new();

        for (name, a) in self.assets {
            let issuer = s.actors.iter().position(|n| *n == a.issuer).ok_or(Fault::Missing)?;
            let asset = unit(&name)?;

            assets.insert(name, index(m.instruments.len())?);

            m.instruments.push(Instrument {
                issuer: index(issuer)?,
                asset,
                unit: unit(&a.currency)?,
                increment: 1,
                multiplier: 1,
                mark: a.mark,
                price_feed: None,
            });
        }

        for (name, b) in self.books {
            let venue = index(m.venues.len())?;
            let fee_account = account(&b.operator)?;
            let operator = s.accounts[fee_account as usize].owner;
            let clearing_route = index(s.routes.len())?;

            s.routes.push(RouteIr {
                name: format!("{name}.clear"),
                source: operator,
                recipient: operator,
                fields: vec![],
                event: "std.exchange.Clear".into(),
                ordered: false,
                validity: None,
                call: None,
                actions: vec![EffectIr::Market(MarketOpIr::Clear { venue }).into()],
            });

            let mut tape = Vec::new();

            for (endpoint, delay) in b.tape {
                let route = lookup(routes, &endpoint)?;
                let target = &mut s.routes[route as usize];

                target.source = operator;
                target.ordered = true;
                tape.push((route, delay));
            }

            m.venues.push(Venue {
                operator,
                fee_account,
                instrument: lookup(&assets, &b.asset)?,
                fee_per_lot: 0,
                collateral_per_lot: 0,
                tick: 1,
                lot: 1,
                sessions: b.sessions,
                tie: CancellationRule::CancelFirst,
                clearing_route,
                settlement_delay: b.settlement_delay,
                disclosure_delay: 0,
                netting: Netting::Gross,
                auction: None,
            });

            books.insert(name, venue);
            m.institutions.books.push(OrderBook { venue, lottery: b.lottery, tape });
        }

        let institutions = &mut m.institutions;

        let mut mandate = |account: u32| -> Result<u32, Fault> {
            if let Some(&id) = members.get(&account) {
                return Ok(id);
            }

            let id = index(institutions.mandates.len())?;

            members.insert(account, id);
            institutions.mandates.push(Mandate { account, active: true, tickets: None });

            Ok(id)
        };

        // Assign one generation per legal account even across different services.
        for h in self.custody.values() {
            mandate(account(&h.account)?)?;
        }

        for d in self.desks.values() {
            mandate(account(&d.borrower)?)?;
        }

        for (name, h) in self.custody {
            let position = index(m.positions.len())?;
            let account = account(&h.account)?;

            positions.insert(name, position);

            m.positions.push(Position {
                account,
                instrument: lookup(&assets, &h.asset)?,
                opening: h.opening,
                fill: None,
                report: None,
            });

            if let Some(book) = h.book {
                let venue = lookup(&books, &book)?;
                let member = &mut institutions.mandates[members[&account] as usize];
                let first = index(m.tickets.len())?;

                if member.tickets.is_some() {
                    return Err(Fault::Duplicate);
                }

                for side in [Side::Buy, Side::Sell] {
                    m.tickets.push(Ticket { venue, position, side, key: m.tickets.len() as u64 });
                }

                member.tickets = Some([first, first.checked_add(1).ok_or(Fault::Exhausted)?]);
            }
        }

        for (name, d) in self.desks {
            desks.insert(name, index(institutions.desks.len())?);

            institutions.desks.push(CreditDesk {
                lender: account(&d.lender)?,
                borrower: members[&account(&d.borrower)?],
                ceiling: d.ceiling,
                capacity: d.capacity,
            });
        }

        for (name, w) in self.shops {
            let position = lookup(&positions, &w.position)?;

            shops.insert(name, index(institutions.shops.len())?);

            institutions.shops.push(Workshop {
                position,
                producer: members[&m.positions[position as usize].account],
                worker: account(&w.worker)?,
                wage: w.wage,
                product: w.product,
                price: w.price,
                period: w.period,
            });
        }

        for (link, command) in self.commands {
            let &(route, _) = commands.get(&link).ok_or(Fault::Missing)?;
            let member = |name: &str| members.get(&account(name)?).copied().ok_or(Fault::Missing);

            use Operation::*;

            let endpoint = match command.operation {
                Borrow(n) => Endpoint::Borrow(lookup(&desks, &n)?),
                RepayAvailable(n) => Endpoint::RepayAvailable(lookup(&desks, &n)?),
                Refinance(n) => Endpoint::Refinance(lookup(&desks, &n)?),
                Default(n) => Endpoint::Default(lookup(&desks, &n)?),
                Recover(n) => Endpoint::Recover(lookup(&desks, &n)?),
                WriteOff(n) => Endpoint::WriteOff(lookup(&desks, &n)?),
                Hire(n) => Endpoint::Hire(lookup(&shops, &n)?),
                Purchase(n) => Endpoint::Purchase(lookup(&shops, &n)?),
                ReplacePair(n) => Endpoint::ReplacePair(member(&n)?),
                Ioc(n) => Endpoint::Ioc(member(&n)?),
            };

            s.routes[route as usize]
                .actions
                .push(EffectIr::Market(MarketOpIr::Invoke { endpoint, rank: command.rank }).into());
        }

        Ok(Names { books, positions, desks })
    }
}

#[derive(Default)]
pub(super) struct Names {
    books: Map<String, u32>,
    positions: Map<String, u32>,
    desks: Map<String, u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metrics {
    period: u64,
    arm: String,
    requests: Map<String, Metric>,
}

#[derive(Serialize, Deserialize)]
enum Metric {
    Balance(String),
    Paid(String),
    Position(String),
    Principal(String),
    Traffic(String),
    Accepted(String),
    Rejected(String),
    Quantity(String),
    Amount(String),
    Traded(String),
    LastPrice(String),
}

impl Metrics {
    pub(super) fn resolve(
        self,
        p: &super::DynamicPlan,
        paths: &[String],
        names: &Names,
    ) -> Result<millrace::series::SeriesIr, Fault> {
        use Metric::*;
        use millrace::series::{Audience, Request, SeriesIr, Source};

        let routes: Map<_, _> = p.routes.iter().enumerate().map(|(i, r)| (r.name.clone(), i as u32)).collect();
        let accounts: Map<_, _> = paths.iter().enumerate().map(|(i, n)| (n.clone(), i as u32)).collect();

        let scalar = |i: u32, axis: Option<&millrace_execution_ir::families::Axis>| match axis {
            Some(a) if a.range(i).len() != 1 => Err(Fault::Type),
            Some(a) => Ok(a.slot(i, 0)),
            None => Ok(i),
        };

        let f = p.families.as_deref();
        let account = |n: &str| scalar(lookup(&accounts, n)?, f.map(|a| &a.accounts));
        let mut requests = vec![];

        for (name, m) in self.requests {
            let source = match m {
                Balance(n) => Source::Balance(account(&n)?),
                Paid(n) => Source::Paid(account(&n)?),
                Position(n) => Source::Position(scalar(lookup(&names.positions, &n)?, f.map(|a| &a.positions))?),
                Principal(n) => Source::Principal(lookup(&names.desks, &n)?),
                Traffic(n) => Source::Traffic(lookup(&routes, &n)?),
                Accepted(n) => Source::Accepted(lookup(&routes, &n)?),
                Rejected(n) => Source::Rejected(lookup(&routes, &n)?),
                Quantity(n) => Source::Quantity(lookup(&routes, &n)?),
                Amount(n) => Source::Amount(lookup(&routes, &n)?),
                Traded(n) => Source::Traded(lookup(&names.books, &n)?),
                LastPrice(n) => {
                    let route = scalar(lookup(&routes, &n)?, f.map(|a| &a.routes))?;

                    if !p
                        .market
                        .institutions
                        .books
                        .iter()
                        .any(|b| b.tape.iter().any(|&(r, _)| r == route))
                    {
                        return Err(Fault::Access);
                    }

                    Source::Observation { route, field: 1 }
                }
            };

            requests.push(Request {
                name,
                source,
                audience: Audience::Owner,
                expected: None,
            });
        }

        Ok(SeriesIr { arm: self.arm, period: self.period, requests })
    }
}
