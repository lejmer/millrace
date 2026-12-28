//! Render bounded pages directly from the packed trace. Sequence is the
//! commit order, while tick and batch identify the economic boundary.
use super::{L, PAGE, View, clean, table, time};
use millrace::{
    dynamics::{Outcome, Record},
    market::{Decision, Refusal, Service, Side},
};
use millrace_symbols::dynamics::DeliveryOrigin;
use std::io::{self, Write};

impl View<'_> {
    fn delivery(&self, id: u64) -> String {
        let (origin, n) = DeliveryOrigin::classify(id);

        let label = match origin {
            DeliveryOrigin::Input => L::Input,
            DeliveryOrigin::Calendar => L::Calendar,
            DeliveryOrigin::Generated => L::Generated,
        };

        format!("{} #{n}", self.label(label))
    }

    pub(super) fn activity(&self, out: &mut impl Write) -> io::Result<()> {
        let trace = self.report.run.trace();

        if !self.plan().trace {
            return self.layout.hint(out, 2, self.label(L::NoTrace));
        }

        if trace.is_empty() {
            return Ok(());
        }

        self.section(
            out,
            if self.verbose {
                L::Trace
            } else {
                L::Activity
            },
        )?;

        let mut headers = vec![L::Route, L::TickBatch, L::Delivery];

        if self.verbose {
            headers.push(L::Sequence);
        }

        headers.push(L::Effect);

        let headers: Vec<_> = headers.iter().map(|&l| self.label(l)).collect();
        let mut pages = table::Pages::new(self.layout, &headers).with_descriptions();
        let mut rows = Vec::with_capacity(PAGE);

        if self.verbose {
            for record in trace.iter() {
                rows.push(self.row(record));

                if rows.len() == PAGE {
                    self.page(out, &mut pages, &mut rows)?;
                }
            }
        } else {
            // Inspect at most a fixed prefix and suffix even for a run
            // dominated by dispatch and scheduling bookkeeping.
            let keep = |r: &Record| !matches!(r.outcome, Outcome::Delivery | Outcome::Queued(_));
            let head = trace.iter().take(128).filter(keep);
            let tail = trace.from_index(trace.len().saturating_sub(128).max(128)).filter(keep);
            let mut selected = Vec::with_capacity(PAGE);
            let mut recent = std::collections::VecDeque::with_capacity(PAGE / 2);

            for r in head.chain(tail) {
                if selected.len() < PAGE / 2 {
                    selected.push(r);
                } else {
                    if recent.len() == PAGE / 2 {
                        recent.pop_front();
                    }

                    recent.push_back(r);
                }
            }

            selected.extend(recent);

            if selected.is_empty() {
                selected.extend(trace.iter().take(PAGE));
            }

            if selected.len() < trace.len() {
                self.layout.hint(out, 4, self.label(L::PreviewTrace))?;
                writeln!(out)?;
            }

            rows.extend(selected.into_iter().map(|r| self.row(r)));
        }

        if !rows.is_empty() {
            self.page(out, &mut pages, &mut rows)?;
        }

        Ok(())
    }

    fn page(&self, out: &mut impl Write, pages: &mut table::Pages<'_>, rows: &mut Vec<Vec<String>>) -> io::Result<()> {
        let names = self.layout.names(rows.iter().map(|row| row[0].clone()), 4);

        for (row, name) in rows.iter_mut().zip(names.labels) {
            row[0] = name;
        }

        pages.write(out, rows)?;
        rows.clear();

        Ok(())
    }

    fn row(&self, r: Record) -> Vec<String> {
        let route = self.plan().route_name(r.route);
        let mut row = vec![clean(&route), time(r.at), self.delivery(r.delivery)];

        if self.verbose {
            row.push(r.sequence.to_string());
        }

        let effect = match r.outcome {
            Outcome::Delivery => self.label(L::Delivered),
            Outcome::Market(i) => self.decision(&self.report.run.market().events[i].decision),
            Outcome::Queued(id) => format!("{} → {}", self.label(L::Queued), self.delivery(id)),
            Outcome::Cancelled(id) => format!("{} {}", self.label(L::Cancelled), self.delivery(id)),
            Outcome::Write(i, value) => {
                format!("{} → {}", clean(&self.plan().state_info(i).1.name), self.value(value))
            }
            Outcome::Record(value) => format!("{} {}", self.label(L::Recorded), self.value(value)),
            Outcome::Published(i, value) => format!("{} #{i}  {}", self.label(L::Published), self.value(value)),
            Outcome::Payment { from, to, amount, accepted } => {
                let accounts = &self.plan().accounts;
                let payer = &accounts[from as usize];
                let payee = &accounts[to as usize];

                let status = if accepted {
                    L::Paid
                } else {
                    L::Rejected
                };

                let mut payment = format!("{} {}", self.label(status), self.money(amount, payer.unit));

                if self.verbose {
                    payment.push_str(&format!("  {} → {}", self.actor(payer.owner), self.actor(payee.owner)));
                }

                payment
            }
            Outcome::Routed { link, delivery } => {
                format!("{} #{link} → {}", self.label(L::Link), self.delivery(delivery))
            }
            Outcome::Crossing(i) => format!("{} #{i}", self.label(L::Crossing)),
            Outcome::Rate(i, x) => format!("{} #{i} → {x}", self.label(L::Rate)),
            Outcome::Intensity(i, x) => format!("{} #{i} → {x}", self.label(L::Intensity)),
            Outcome::Observed(i, x) => format!("{} #{i}  {x}", self.label(L::Observed)),
            Outcome::Jump(i, x) => format!("{} #{i}  {x}", self.label(L::Jump)),
        };

        row.push(effect);

        row
    }

    fn decision(&self, decision: &Decision) -> String {
        let market = &self.plan().market;
        let label = |key| self.label(key);

        let result = |text: String, ok: bool| {
            if ok {
                text
            } else {
                format!("{}  {text}", label(L::Rejected))
            }
        };

        match *decision {
            Decision::Fill(i) => format!("{} #{i}  {}", label(L::Trade), label(L::Filled)),
            Decision::Settled(i) => format!("{} #{i}  {}", label(L::Trade), label(L::Settled)),
            Decision::Deferred(i) => format!("{} #{i}  {}", label(L::Trade), label(L::Deferred)),
            Decision::Order { ticket, quantity, limit, amend, refusal } => {
                let t = &market.tickets[ticket as usize];
                let venue = &market.venues[t.venue as usize];
                let unit = market.instruments[venue.instrument as usize].unit;

                let side = match t.side {
                    Side::Buy => L::Buy,
                    Side::Sell => L::Sell,
                };

                let mut text = format!("{} {quantity} @ {}", label(side), self.money(limit, unit));

                if amend {
                    text = format!("{}  {text}", label(L::Amend));
                }

                if let Some(reason) = refusal {
                    let reason = match reason {
                        Refusal::Session => L::Session,
                        Refusal::Tick => L::Tick,
                        Refusal::Lot => L::Lot,
                        Refusal::Status => L::Status,
                        Refusal::Inventory => L::Inventory,
                        Refusal::Collateral => L::Collateral,
                    };

                    text = format!("{}  {text} ({})", label(L::Rejected), label(reason));
                }

                text
            }
            Decision::Withdrawal { ticket, accepted } => result(format!("{} #{ticket}", label(L::Withdraw)), accepted),
            Decision::SelfTradePrevented { ticket } => format!("{} #{ticket}", label(L::Prevented)),
            Decision::Shortfall { account, missing, .. } => {
                let a = &self.plan().accounts[account as usize];

                format!(
                    "{}  {}  {}",
                    label(L::Shortfall),
                    self.actor(a.owner),
                    self.money(missing, a.unit)
                )
            }
            Decision::Institution(r) => {
                use millrace::market::Endpoint::*;

                let i = r.endpoint.index();

                let action = match r.endpoint {
                    Enter(_) => L::EnterMandate,
                    Exit(_) => L::ExitMandate,
                    Replace(_) => L::ReplaceMandate,
                    Borrow(_) => L::Loan,
                    RepayAvailable(_) => L::Repay,
                    Default(_) => L::Defaulted,
                    Recover(_) => L::Recover,
                    WriteOff(_) => L::WriteOff,
                    Refinance(_) => L::Refinance,
                    Hire(_) => L::Hire,
                    Purchase(_) => L::Purchase,
                    ReplacePair(_) => L::ReplacePair,
                    Ioc(_) => L::Ioc,
                };

                let mut text = format!("{} #{i}", label(action));

                if r.serial > 0 {
                    text.push_str(&format!(" · {} #{}", label(L::Claim), r.serial));
                }

                if r.amount > 0 {
                    let a = match r.endpoint {
                        Hire(_) | Purchase(_) => market.institutions.shops[i as usize].worker,
                        _ => market.institutions.desks[i as usize].lender,
                    };

                    text.push_str(&format!("  {}", self.money(r.amount, self.plan().accounts[a as usize].unit)));
                }

                result(text, r.accepted)
            }
            Decision::Contract { claim, operation, accepted, balance } => {
                let action = match operation {
                    Service::Interest { .. } => L::Interest,
                    Service::Repay => L::Repay,
                    Service::Default => L::Defaulted,
                    Service::Recover => L::Recover,
                    Service::WriteOff => L::WriteOff,
                };

                let loan = &self.plan().claims[claim as usize];
                let unit = self.plan().accounts[loan.from as usize].unit;

                result(
                    format!(
                        "{} #{} → {} {}",
                        label(action),
                        loan.key,
                        label(L::Balance),
                        self.money(balance, unit)
                    ),
                    accepted,
                )
            }
            Decision::Supply { position, delta, accepted } => {
                result(format!("{} #{position}  {delta:+}", label(L::Supply)), accepted)
            }
            Decision::Move { from, to, quantity, accepted } => {
                result(format!("{} {quantity}  #{from} → #{to}", label(L::Move)), accepted)
            }
            Decision::Mark { instrument, price } => {
                let asset = &market.instruments[instrument as usize];

                format!(
                    "{} {}  {}",
                    label(L::Mark),
                    self.unit(asset.asset),
                    self.money(price, asset.unit)
                )
            }
            Decision::Conversion { quote, amount, received } => {
                let q = &market.quotes[quote as usize];
                let text = format!("{} {}", label(L::Conversion), self.money(amount, q.base));

                match received {
                    Some(value) => format!("{text} → {}", self.money(value, q.terms)),
                    None => result(text, false),
                }
            }
            Decision::Solution { problem, visited, fallback, .. } => {
                let mut text = format!("{} #{problem}  {} {visited}", label(L::Solution), label(L::Visited));

                if fallback {
                    text.push_str(&format!("  {}", label(L::Fallback)));
                }

                text
            }
        }
    }
}
