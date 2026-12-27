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
    pub(super) assets: Map<String, Asset>,
    pub(super) custody: Map<String, Holding>,
    pub(super) books: Map<String, Exchange>,
    pub(super) desks: Map<String, Credit>,
    pub(super) shops: Map<String, Shop>,
    pub(super) commands: Map<String, Command>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asset {
    pub(super) issuer: String,
    pub(super) currency: String,
    pub(super) mark: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Holding {
    pub(super) account: String,
    pub(super) asset: String,
    pub(super) opening: i64,
    pub(super) book: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exchange {
    pub(super) operator: String,
    pub(super) asset: String,
    pub(super) lottery: u64,
    pub(super) sessions: Vec<(u64, u64)>,
    pub(super) settlement_delay: u64,
    #[serde(default)]
    pub(super) tape: Map<String, u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Credit {
    pub(super) lender: String,
    pub(super) borrower: String,
    pub(super) ceiling: i64,
    pub(super) capacity: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shop {
    pub(super) position: String,
    pub(super) worker: String,
    pub(super) wage: i64,
    pub(super) product: i64,
    pub(super) price: i64,
    pub(super) period: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    pub(super) operation: Operation,
    #[serde(default)]
    pub(super) rank: u32,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Operation {
    Handler,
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

struct Installed {
    names: Names,
    shops: Map<String, u32>,
    members: Map<u32, u32>,
}

impl Installed {
    fn endpoint(
        &self,
        operation: Operation,
        rank: u32,
        accounts: &Map<String, u32>,
    ) -> Result<Option<Endpoint>, Fault> {
        let member = |name: &str| self.members.get(&lookup(accounts, name)?).copied().ok_or(Fault::Missing);

        use Operation::*;

        let endpoint = match operation {
            Handler if rank == 0 => return Ok(None),
            Handler => return Err(Fault::Type),
            Borrow(n) => Endpoint::Borrow(lookup(&self.names.desks, &n)?),
            RepayAvailable(n) => Endpoint::RepayAvailable(lookup(&self.names.desks, &n)?),
            Refinance(n) => Endpoint::Refinance(lookup(&self.names.desks, &n)?),
            Default(n) => Endpoint::Default(lookup(&self.names.desks, &n)?),
            Recover(n) => Endpoint::Recover(lookup(&self.names.desks, &n)?),
            WriteOff(n) => Endpoint::WriteOff(lookup(&self.names.desks, &n)?),
            Hire(n) => Endpoint::Hire(lookup(&self.shops, &n)?),
            Purchase(n) => Endpoint::Purchase(lookup(&self.shops, &n)?),
            ReplacePair(n) => Endpoint::ReplacePair(member(&n)?),
            Ioc(n) => Endpoint::Ioc(member(&n)?),
        };

        Ok(Some(endpoint))
    }
}

impl Services {
    /// A named deployment accounts for every command, including those
    /// deliberately handled entirely by source code.
    pub(super) fn install(
        mut self,
        s: &mut ScenarioIr,
        units: &[String],
        accounts: &Map<String, u32>,
        routes: &Map<String, u32>,
        links: &Map<String, (u32, SourceSpan)>,
        site: SourceSpan,
    ) -> Result<Names, super::Issue> {
        use super::{E, Issue};

        let mut commands = std::mem::take(&mut self.commands);

        let installed = self
            .tables(s, units, accounts, routes)
            .map_err(|f| Issue::new(site, E::Dynamics(f, false)))?;

        for (name, &(route, origin)) in links {
            let Command { operation, rank } = commands
                .remove(name)
                .ok_or_else(|| Issue::source(origin, E::MissingConsumer, name))?;

            let endpoint = installed
                .endpoint(operation, rank, accounts)
                .map_err(|f| Issue::new(origin, E::Dynamics(f, false)))?;

            if let Some(endpoint) = endpoint {
                s.routes[route as usize]
                    .actions
                    .push(EffectIr::Market(MarketOpIr::Invoke { endpoint, rank }).into());
            }
        }

        if let Some((name, _)) = commands.first_key_value() {
            return Err(Issue::source(site, E::Unknown, name));
        }

        Ok(installed.names)
    }

    fn tables(
        self,
        s: &mut ScenarioIr,
        units: &[String],
        accounts: &Map<String, u32>,
        routes: &Map<String, u32>,
    ) -> Result<Installed, Fault> {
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

        Ok(Installed {
            names: Names { books, positions, desks },
            shops,
            members,
        })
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
    pub(super) period: u64,
    pub(super) arm: String,
    pub(super) requests: Map<String, Metric>,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Metric {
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
    ) -> Result<millrace_experiments::series::SeriesIr, Fault> {
        use Metric::*;
        use millrace_experiments::series::{Audience, Request, SeriesIr, Source};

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
