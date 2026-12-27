//! Keep the result independent of local paths, timings and resume history.
use super::Report;
use crate::presentation::machine::Stream;
use millrace::{
    dynamics::{Account, Claim, DynamicPlan, Evidence, Outcome, Realisation, Record, Run, State, Time, Value},
    market,
};
use millrace_symbols::dynamics::DeliveryOrigin;
use serde::{Serialize, Serializer};
use std::io::{self, Write};

#[derive(Serialize)]
struct Metadata<'a> {
    module: &'a str,
    manifest: [u8; 32],
    start: u64,
    through: u64,
    ticks_per_second: u32,
    trace_retained: bool,
    actors: Actors<'a>,
    accounts: &'a [Account],
    claims: &'a [Claim],
    states: States<'a>,
    instruments: &'a [market::Instrument],
    positions: &'a [market::Position],
    #[serde(skip_serializing_if = "Option::is_none")]
    institutions: Option<&'a market::Institutions>,
    tickets: &'a [market::Ticket],
    routes: Routes<'a>,
    units: &'a [String],
    scales: &'a [Option<u8>],
}

struct Actors<'a>(&'a DynamicPlan);

struct States<'a>(&'a DynamicPlan);

impl Serialize for Actors<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq((0..self.0.actor_ids.len() as u32).map(|id| self.0.actor_name(id)))
    }
}

impl Serialize for States<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0.families.is_none() {
            return self.0.state.serialize(s);
        }

        s.collect_seq((0..self.0.state_len() as u32).map(|id| {
            let (owner, state, initial) = self.0.state_info(id);

            State { owner, name: state.name.clone(), initial }
        }))
    }
}

struct Routes<'a>(&'a DynamicPlan);

impl Serialize for Routes<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Route<'a> {
            name: std::borrow::Cow<'a, str>,
            source: u32,
            recipient: u32,
        }

        s.collect_seq((0..self.0.route_ids.len() as u32).map(|id| {
            let r = self.0.route(id);

            Route {
                name: self.0.route_name(id),
                source: r.source,
                recipient: r.recipient,
            }
        }))
    }
}

#[derive(Serialize)]
struct Identity {
    #[serde(serialize_with = "decimal_id")]
    id: u64,
    origin: DeliveryOrigin,
    number: u64,
}

// Even clients that decode JSON numbers as binary64 can join deliveries exactly.
fn decimal_id<S: Serializer>(id: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(id)
}

impl From<u64> for Identity {
    fn from(id: u64) -> Self {
        let (origin, number) = DeliveryOrigin::classify(id);

        Self { id, origin, number }
    }
}

#[derive(Serialize)]
struct Item<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    market: Option<&'a market::Event>,
    record: Record,
    identity: Identity,
    #[serde(skip_serializing_if = "Option::is_none")]
    related: Option<Identity>,
}

#[derive(Serialize)]
struct Market<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    registers: Option<&'a market::Registers>,
    orders: Orders<'a>,
    trades: Trades<'a>,
    solutions: &'a [i64],
    // Without a trace only the latest joint solution per problem survives.
    current_solutions: &'a [market::Event],
}

struct Trades<'a>(&'a Run<'a>);

impl Serialize for Trades<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{Error, SerializeSeq};

        let mut rows = s.serialize_seq(Some(self.0.market().trade_count()))?;

        for trade in self.0.trades().map_err(S::Error::custom)? {
            rows.serialize_element(&trade.map_err(S::Error::custom)?)?;
        }

        rows.end()
    }
}

struct Orders<'a>(&'a [market::Order]);

impl Serialize for Orders<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Order {
            remaining: i64,
            price: i64,
            status: market::Status,
            priority: u64,
        }

        s.collect_seq(self.0.iter().map(|o| Order {
            remaining: o.remaining,
            price: o.price,
            status: o.status,
            priority: o.priority,
        }))
    }
}

struct Processes<'a>(&'a Run<'a>);

impl Serialize for Processes<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq((0..self.0.plan().processes.len()).map(|i| self.0.process(i as u32)))
    }
}

#[derive(Serialize)]
struct Summary<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    series: Option<&'a super::Periods<'a>>,
    tick: u64,
    last_batch: Option<Time>,
    paused: bool,
    pending: usize,
    records: usize,
    balances: &'a [i64],
    state: &'a [Value],
    market: Market<'a>,
    resources: &'a market::Resources,
    posted: &'a [bool],
    realisation: Realisation,
    evidence: Evidence,
    processes: Processes<'a>,
}

pub(super) fn write(out: &mut impl Write, report: &Report<'_>, lines: bool) -> io::Result<()> {
    let run = report.run;
    let plan = run.plan();
    let mut stream = Stream::new(lines);

    stream.begin(
        out,
        "simulate",
        &Metadata {
            module: report.module,
            manifest: plan.digest,
            start: plan.start,
            through: report.through,
            ticks_per_second: plan.hz,
            trace_retained: plan.trace,
            actors: Actors(plan),
            routes: Routes(plan),
            accounts: &plan.accounts,
            claims: &plan.claims,
            states: States(plan),
            instruments: &plan.market.instruments,
            positions: &plan.market.positions,
            institutions: run.market().registers.as_ref().map(|_| &plan.market.institutions),
            tickets: &plan.market.tickets,
            units: report.units,
            scales: report.scales,
        },
    )?;

    let market = run.market();

    for record in run.trace().iter() {
        let related = match record.outcome {
            Outcome::Queued(id) | Outcome::Cancelled(id) | Outcome::Routed { delivery: id, .. } => Some(id.into()),
            _ => None,
        };

        let event = match record.outcome {
            Outcome::Market(i) => Some(&market.events[i]),
            _ => None,
        };

        stream.emit_buffered(
            out,
            Item {
                market: event,
                identity: record.delivery.into(),
                record,
                related,
            },
        )?;
    }

    stream.finish(
        out,
        Summary {
            series: report.series.as_ref(),
            tick: run.tick(),
            last_batch: run.last_batch(),
            paused: report.paused,
            pending: run.pending(),
            records: run.trace().len(),
            balances: run.balances(),
            state: run.state(),
            market: Market {
                registers: market.registers.as_deref(),
                orders: Orders(&market.book.orders),
                trades: Trades(run),
                solutions: &market.solutions,
                current_solutions: if plan.trace {
                    &[]
                } else {
                    &market.events
                },
            },
            resources: run.resources(),
            posted: run.posted(),
            realisation: run.realisation(),
            evidence: run.evidence(),
            processes: Processes(run),
        },
    )
}
