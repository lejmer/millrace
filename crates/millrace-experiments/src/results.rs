//! Project authoritative committed facts, without inspecting any report text.
mod schema;

use millrace_markets::{Decision, Refusal};
use millrace_results::{Cell, Cell::*, Sink};
use millrace_runtime::dynamics::{Commit, Outcome, Run};
use millrace_symbols::{dynamics::Value, market::Service};
use schema::Table;
pub use schema::{defaults, schemas};
use std::io;

macro_rules! row {
    ($out:expr,$table:ident,$($v:expr),+ $(,)?) => {
        if $out.selected(Table::$table as usize) {
            $out.push(Table::$table as usize,&[$($v),+])?;
        }
    };
}

macro_rules! typed {
    ($out:expr,$table:ident,$v:expr,$($key:expr),+) => {{
        if $out.selected(Table::$table as usize) {
            let [kind,integer,denominator,real,boolean,unit,asset]=value($v);
            row!($out,$table,$($key),+,kind,integer,denominator,real,boolean,unit,asset);
        }
    }};
}

mod snapshot;

pub use snapshot::snapshot;

fn index(i: usize) -> Cell<'static> {
    U64(i as u64)
}

fn value(v: Value) -> [Cell<'static>; 7] {
    match v {
        Value::Bool(x) => [Text("bool"), Null, Null, Null, Bool(x), Null, Null],
        Value::Int(x) => [Text("int"), I64(x), Null, Null, Null, Null, Null],
        Value::Real(x) => [Text("real"), Null, Null, F64(x), Null, Null, Null],
        Value::Ratio { numerator, denominator } => [
            Text("ratio"),
            I64(numerator),
            I64(denominator),
            Null,
            Null,
            Null,
            Null,
        ],
        Value::Shares { asset, units } => [
            Text("shares"),
            I64(units),
            Null,
            Null,
            Null,
            Null,
            index(asset),
        ],
        Value::LotSize { asset, units } => [
            Text("lot_size"),
            I64(units),
            Null,
            Null,
            Null,
            Null,
            index(asset),
        ],
        Value::Price { asset, unit, minor } => [
            Text("price"),
            I64(minor),
            Null,
            Null,
            Null,
            index(unit),
            index(asset),
        ],
        Value::Money { unit, minor } => [
            Text("money"),
            I64(minor),
            Null,
            Null,
            Null,
            index(unit),
            Null,
        ],
        Value::Account(i) => [
            Text("account"),
            I64(i64::try_from(i).expect("validated account index")),
            Null,
            Null,
            Null,
            Null,
            Null,
        ],
    }
}

pub fn capture(out: &impl Sink) -> Commit {
    Commit::new(out.selected(Table::Deliveries as usize) || out.selected(Table::Payloads as usize))
}

pub fn committed(out: &mut impl Sink, run: &Run<'_>, commit: &Commit) -> io::Result<()> {
    for d in commit.deliveries() {
        row!(
            out,
            Deliveries,
            U64(d.id),
            U64(run.sequence()),
            U64(d.at.tick),
            U64(d.at.batch),
            U64(d.occurred),
            U64(d.occurrence),
            U64(d.revision),
            index(d.route),
            d.precedence.map_or(Null, index)
        );

        if out.selected(Table::Payloads as usize) {
            for (i, v) in d.fields.iter().enumerate() {
                typed!(out, Payloads, v, U64(d.id), index(i));
            }
        }
    }

    for (i, r) in commit.records().iter().enumerate() {
        macro_rules! fact {
            ($table:ident,$($x:expr),+ $(,)?) => {
                row!(out,$table,U64(r.sequence),index(i),U64(r.at.tick),U64(r.at.batch),U64(r.delivery),index(r.route),$($x),+)
            };
        }

        match r.outcome {
            Outcome::Delivery => {}
            Outcome::Payment { from, to, amount, accepted } => fact!(
                Payments,
                index(from),
                index(to),
                index(run.plan().accounts[from].unit),
                I64(amount),
                Bool(accepted)
            ),
            Outcome::Queued(d) => fact!(Connections, Text("queued"), U64(d), Null),
            Outcome::Cancelled(d) => fact!(Connections, Text("cancelled"), U64(d), Null),
            Outcome::Routed { link, delivery } => fact!(Connections, Text("routed"), U64(delivery), U64(link)),
            Outcome::Write(s, v) => typed!(
                out,
                Changes,
                v,
                U64(r.sequence),
                index(i),
                U64(r.at.tick),
                U64(r.at.batch),
                U64(r.delivery),
                index(r.route),
                index(s)
            ),
            Outcome::Record(v) | Outcome::Published(_, v) => {
                let key = if let Outcome::Published(k, _) = r.outcome {
                    index(k)
                } else {
                    Null
                };

                typed!(
                    out,
                    Observations,
                    v,
                    U64(r.sequence),
                    index(i),
                    U64(r.at.tick),
                    U64(r.at.batch),
                    U64(r.delivery),
                    index(r.route),
                    key
                );
            }
            Outcome::Crossing(p) => fact!(Flows, index(p), Text("crossing"), Null),
            Outcome::Rate(p, v) => fact!(Flows, index(p), Text("rate"), F64(v)),
            Outcome::Intensity(p, v) => fact!(Flows, index(p), Text("intensity"), F64(v)),
            Outcome::Observed(p, v) => fact!(Flows, index(p), Text("observed"), F64(v)),
            Outcome::Jump(p, v) => fact!(Flows, index(p), Text("jump"), F64(v)),
            Outcome::Market(k) => {
                let event = commit.event(k).ok_or(io::ErrorKind::InvalidData)?;
                let site = index(event.site);

                match event.decision {
                    Decision::Institution(r) => {
                        use millrace_symbols::institutions::Endpoint::*;

                        let op = match r.endpoint {
                            Enter(_) => "enter",
                            Exit(_) => "exit",
                            Replace(_) => "replace",
                            Borrow(_) => "borrow",
                            RepayAvailable(_) => "repay_available",
                            Default(_) => "default",
                            Recover(_) => "recover",
                            WriteOff(_) => "write_off",
                            Refinance(_) => "refinance",
                            Hire(_) => "hire",
                            Purchase(_) => "purchase",
                            ReplacePair(_) => "replace_pair",
                            Ioc(_) => "ioc",
                        };

                        fact!(
                            Institutions,
                            site,
                            Text(op),
                            index(r.endpoint.index()),
                            I64(r.generation),
                            if r.serial == 0 {
                                Null
                            } else {
                                I64(r.serial)
                            },
                            I64(r.amount),
                            I64(r.quantity),
                            Bool(r.accepted)
                        );
                    }
                    Decision::Supply { position, delta, accepted } => {
                        fact!(Transfers, site, Null, index(position), I64(delta), Bool(accepted))
                    }
                    Decision::Move { from, to, quantity, accepted } => {
                        fact!(Transfers, site, index(from), index(to), I64(quantity), Bool(accepted))
                    }
                    Decision::Mark { instrument, price } => fact!(Marks, site, index(instrument), I64(price)),
                    Decision::Contract { claim, operation, accepted, balance } => {
                        let (op, points) = match operation {
                            Service::Interest { basis_points } => ("interest", U64(u64::from(basis_points))),
                            Service::Repay => ("repay", Null),
                            Service::Default => ("default", Null),
                            Service::Recover => ("recover", Null),
                            Service::WriteOff => ("write_off", Null),
                        };

                        fact!(Contracts, site, index(claim), Text(op), points, Bool(accepted), I64(balance));
                    }
                    Decision::Conversion { quote, amount, received } => {
                        fact!(Conversions, site, index(quote), I64(amount), received.map_or(Null, I64))
                    }
                    Decision::Order { ticket, quantity, limit, amend, refusal } => {
                        let reason = refusal.map_or(Null, |f| {
                            Text(match f {
                                Refusal::Session => "session",
                                Refusal::Tick => "tick",
                                Refusal::Lot => "lot",
                                Refusal::Status => "status",
                                Refusal::Inventory => "inventory",
                                Refusal::Collateral => "collateral",
                            })
                        });

                        fact!(
                            Orders,
                            site,
                            index(ticket),
                            Text(if amend {
                                "amend"
                            } else {
                                "submit"
                            }),
                            I64(quantity),
                            I64(limit),
                            Bool(refusal.is_none()),
                            reason
                        );
                    }
                    Decision::Withdrawal { ticket, accepted } => {
                        fact!(Orders, site, index(ticket), Text("withdraw"), Null, Null, Bool(accepted), Null)
                    }
                    Decision::SelfTradePrevented { ticket } => fact!(
                        Orders,
                        site,
                        index(ticket),
                        Text("prevent_self_trade"),
                        Null,
                        Null,
                        Bool(false),
                        Null
                    ),
                    Decision::Fill(k) => fact!(Settlements, site, index(k), Text("fill")),
                    Decision::Deferred(k) => fact!(Settlements, site, index(k), Text("deferred")),
                    Decision::Settled(k) => fact!(Settlements, site, index(k), Text("settled")),
                    Decision::Shortfall { venue, account, missing } => {
                        fact!(Shortfalls, site, index(venue), index(account), I64(missing))
                    }
                    Decision::Solution { problem, ref values, visited, fallback } => {
                        for (j, &v) in commit
                            .solution(values.clone())
                            .ok_or(io::ErrorKind::InvalidData)?
                            .iter()
                            .enumerate()
                        {
                            fact!(Solutions, site, index(problem), index(j), I64(v), U64(visited), Bool(fallback));
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

pub fn sample(out: &mut impl Sink, grid: &crate::series::Plan, s: crate::series::Sample) -> io::Result<()> {
    use millrace_symbols::dynamics::Kind;

    let [kind, integer, denominator, real, boolean, unit, asset] = match s.value {
        Some(v) => value(v),
        None => {
            let (kind, unit, asset) = match grid.kinds()[s.request] {
                Kind::Money(u) => ("money", index(u), Null),
                Kind::Price { unit, asset } => ("price", index(unit), index(asset)),
                Kind::Shares(a) => ("shares", Null, index(a)),
                Kind::LotSize(a) => ("lot_size", Null, index(a)),
                Kind::Ratio => ("ratio", Null, Null),
                Kind::Int => ("int", Null, Null),
                Kind::Real => ("real", Null, Null),
                Kind::Bool => ("bool", Null, Null),
                Kind::Account(_) => unreachable!(),
            };

            [Text(kind), Null, Null, Null, Null, unit, asset]
        }
    };

    let w = s.witness;
    let spec = grid.specification();

    row!(
        out,
        Series,
        index(s.request),
        U64(s.period),
        U64(s.ordinal),
        Text(&spec.requests[s.request].name),
        Text(&spec.arm),
        U64(s.start),
        U64(s.close),
        s.actor.map_or(Null, index),
        s.member.map_or(Null, U64),
        s.frequency.map_or(Null, U64),
        w.map_or(Null, |e| U64(e.delivery)),
        w.map_or(Null, |e| U64(e.occurrence)),
        w.map_or(Null, |e| U64(e.revision)),
        w.map_or(Null, |e| U64(e.occurred)),
        w.map_or(Null, |e| U64(e.visible.tick)),
        w.map_or(Null, |e| U64(e.visible.batch)),
        w.and_then(|e| e.precedence).map_or(Null, index),
        kind,
        integer,
        denominator,
        real,
        boolean,
        unit,
        asset
    );

    Ok(())
}

pub fn includes_series(out: &impl Sink) -> bool {
    out.selected(Table::Series as usize)
}
