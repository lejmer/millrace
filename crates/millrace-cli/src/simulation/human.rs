//! Summarise the economic result first. Expand retained evidence on demand.
mod activity;
mod amounts;

use super::Report;
use crate::{
    command::Presentation,
    presentation::{layout::Layout, layout_width, style::Palette, table},
    report::Renderer,
};
use millrace::dynamics::{DynamicPlan, Time};
use millrace_messages::{Label as L, Locale};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

const PAGE: usize = 16;

struct View<'a> {
    report: &'a Report<'a>,
    layout: Layout,
    locale: Locale,
    verbose: bool,
    quiet: bool,
    units: Vec<String>,
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

fn time(at: Time) -> String {
    format!("{} / {}", at.tick, at.batch)
}

pub(super) fn write(
    out: &mut impl Write,
    report: &Report<'_>,
    settings: &Presentation,
    renderer: &Renderer,
) -> io::Result<()> {
    let view = View {
        units: amounts::names(report.units, settings.full_names),
        report,
        locale: renderer.locale,
        verbose: settings.feedback.verbose > 0,
        quiet: settings.feedback.quiet,
        layout: Layout {
            width: layout_width(settings.width),
            full_names: settings.full_names,
            paint: Palette(renderer.stdout_colour != anstream::ColorChoice::Never),
        },
    };

    view.header(out)?;
    view.trades(out)?;

    if !settings.feedback.quiet && (settings.dataset.destination.is_none() || view.verbose) {
        view.activity(out)?;
    }

    view.periods(out)?;
    view.balances(out)?;
    view.claims(out)?;
    view.state(out)?;

    if view.verbose {
        view.evidence(out)?;
    }

    Ok(())
}

impl View<'_> {
    fn plan(&self) -> &DynamicPlan {
        self.report.run.plan()
    }

    fn label(&self, key: L) -> String {
        self.locale.label(key)
    }

    fn at(&self, at: Time) -> String {
        format!("{} {}  {} {}", self.label(L::Tick), at.tick, self.label(L::Batch), at.batch)
    }

    fn actor(&self, id: u32) -> String {
        clean(&self.plan().actor_name(id))
    }

    fn header(&self, out: &mut impl Write) -> io::Result<()> {
        let r = self.report;
        let run = r.run;

        let status = if r.paused {
            L::Paused
        } else {
            L::Completed
        };

        self.layout
            .title(out, &self.label(L::Simulation), r.module, &self.label(status), false)?;

        writeln!(out)?;

        let mut rows = vec![];

        if !self.quiet {
            let label = if r.from_source {
                L::Source
            } else {
                L::Manifest
            };

            rows.push((label, clean(&r.manifest.to_string_lossy())));
            rows.push((L::Clock, self.plan().hz.to_string()));

            let length = crate::presentation::quantity::run_length(self.plan().start, r.through, self.plan().hz);

            rows.push((L::RunLength, length));
        }

        if let Some((path, tick, batch)) = r.restored {
            rows.push((L::Restored, clean(&path.to_string_lossy())));

            if let Some(at) = batch {
                rows.push((L::ResumedAfter, self.at(at)));
            } else {
                rows.push((L::StartedAt, tick.to_string()));
            }
        }

        rows.push((L::Tick, run.tick().to_string()));

        if r.paused {
            rows.push((L::Through, r.through.to_string()));
        }

        if let Some(at) = run.last_batch()
            && !self.quiet
        {
            rows.push((L::LastBatch, self.at(at)));
        }

        rows.push((L::Pending, run.pending().to_string()));

        if run.market().trade_count() > 0 {
            rows.push((L::Trades, run.market().trade_count().to_string()));
        }

        if !self.quiet && self.plan().trace {
            rows.push((L::Records, run.trace().len().to_string()));
        }

        if let Some(path) = r.saved {
            rows.push((L::Saved, clean(&path.to_string_lossy())));
        }

        self.fields(out, &rows)
    }

    fn periods(&self, out: &mut impl Write) -> io::Result<()> {
        let Some(s) = &self.report.series else {
            return Ok(());
        };

        self.section(out, L::Series)?;

        let mut rows = vec![(L::Periods, (s.coverage.next - s.coverage.first).to_string())];

        if s.partial_ticks > 0 {
            rows.push((L::PartialTicks, s.partial_ticks.to_string()));
        }

        if s.coverage.next > s.coverage.first {
            rows.push((
                L::Through,
                (self.plan().start + s.coverage.next * s.grid.period - 1).to_string(),
            ));
        }

        self.fields(out, &rows)?;

        if self.quiet {
            return Ok(());
        }

        let mut values = vec![];

        for sample in s.last.iter().flatten().take(PAGE) {
            let name = &s.grid.requests[sample.request].name;
            let value = sample.value.map_or_else(|| self.label(L::AbsentReading), |v| self.value(v));

            values.push(vec![name.clone(), value]);
        }

        if !values.is_empty() {
            writeln!(out)?;

            let names = self.layout.names(values.iter().map(|r| r[0].clone()), 4);

            for (row, name) in values.iter_mut().zip(names.labels) {
                row[0] = name;
            }

            table::write(out, self.layout, &[self.label(L::Output), self.label(L::Value)], &values)?;
        }

        Ok(())
    }

    fn fields(&self, out: &mut impl Write, rows: &[(L, String)]) -> io::Result<()> {
        self.layout.fields(out, self.locale, rows)
    }

    fn section(&self, out: &mut impl Write, title: L) -> io::Result<()> {
        writeln!(out, "\n  {}", self.layout.paint.header(self.label(title)))
    }

    fn more(&self, out: &mut impl Write) -> io::Result<()> {
        self.layout.hint(out, 4, self.label(L::More))
    }

    fn trades(&self, out: &mut impl Write) -> io::Result<()> {
        let trades = self.report.run.trades()?;
        let paint = self.layout.paint;

        for (id, trade) in trades.enumerate() {
            let t = trade?;

            if !self.verbose && id == PAGE {
                return self.more(out);
            }

            let m = &self.plan().market;
            let venue = &m.venues[t.venue as usize];
            let asset = &m.instruments[venue.instrument as usize];

            let owner = |ticket: u32| {
                let p = m.tickets[ticket as usize].position;
                let account = m.positions[p as usize].account;

                self.actor(self.plan().accounts[account as usize].owner)
            };

            let status = if t.settled.is_some() {
                L::Settled
            } else {
                L::Outstanding
            };

            writeln!(
                out,
                "\n  {}  {}  {}  {}",
                paint.header(self.label(L::Trade)),
                paint.name(format_args!("#{id}")),
                paint.symbol("·"),
                paint.value(self.label(status))
            )?;

            let mut rows = vec![
                (L::Buyer, owner(t.buy)),
                (L::Seller, owner(t.sell)),
                (L::Quantity, format!("{} {}", t.quantity, self.unit(asset.asset))),
                (L::Price, self.money(t.price, asset.unit)),
                (L::Amount, self.money(t.amount, asset.unit)),
                (L::Fee, self.money(t.fee, asset.unit)),
            ];

            if self.verbose || t.settled.is_none() {
                rows.push((L::Collateral, self.money(t.collateral, asset.unit)));
            }

            rows.push((L::Filled, self.at(t.filled)));
            rows.push((L::Due, self.at(t.due)));

            if let Some(at) = t.settled {
                rows.push((L::Settled, self.at(at)));
            }

            self.fields(out, &rows)?;
        }

        Ok(())
    }

    fn balances(&self, out: &mut impl Write) -> io::Result<()> {
        let run = self.report.run;
        let accounts = &self.plan().accounts;

        if accounts.is_empty() {
            return Ok(());
        }

        self.section(out, L::Balances)?;

        let headers = [L::Account, L::Opening, L::Posted, L::Available].map(|k| self.label(k));
        let mut pages = table::Pages::new(self.layout, &headers);

        for (page, chunk) in accounts.chunks(PAGE).enumerate() {
            if !self.verbose && page > 0 {
                return self.more(out);
            }

            let mut rows = vec![];

            for (i, a) in chunk.iter().enumerate() {
                let id = page * PAGE + i;

                rows.push(vec![
                    format!("{} #{id}", self.actor(a.owner)),
                    self.money(a.opening, a.unit),
                    self.money(run.balances()[id], a.unit),
                    self.money(run.available(id as u32).unwrap(), a.unit),
                ]);
            }

            let names = self.layout.names(rows.iter().map(|r| r[0].clone()), 4);

            for (row, name) in rows.iter_mut().zip(names.labels) {
                row[0] = name;
            }

            pages.write(out, &rows)?;
        }

        Ok(())
    }

    fn claims(&self, out: &mut impl Write) -> io::Result<()> {
        use millrace::market::Phase;

        let run = self.report.run;
        let plan = self.plan();

        let registers = run.market().registers.as_deref();

        if plan.claims.is_empty() && !registers.is_some_and(|r| r.lines.iter().any(|d| !d.loans.is_empty())) {
            return Ok(());
        }

        self.section(out, L::Claims)?;

        let headers = [L::Claim, L::Debtor, L::Creditor, L::Status, L::Balance].map(|k| self.label(k));
        let mut pages = table::Pages::new(self.layout, &headers);

        for (page, chunk) in plan.claims.chunks(PAGE).enumerate() {
            if !self.verbose && page > 0 {
                return self.more(out);
            }

            let mut rows = Vec::with_capacity(chunk.len());

            for (i, claim) in chunk.iter().enumerate() {
                let id = page * PAGE + i;

                let (from, to, balance) = run.exposure(id as u32).expect("planned claim");

                let debtor = &plan.accounts[from as usize];
                let creditor = &plan.accounts[to as usize];

                let status = if claim.loan {
                    match run.resources().debts[id].phase {
                        Phase::Undrawn => L::Undrawn,
                        Phase::Active => L::Active,
                        Phase::Defaulted => L::Defaulted,
                        Phase::Closed => L::Closed,
                        Phase::WrittenOff => L::WrittenOff,
                    }
                } else if run.posted()[id] {
                    L::Posted
                } else {
                    L::Outstanding
                };

                let kind = self.label(if claim.loan {
                    L::Loan
                } else {
                    L::Claim
                });

                rows.push(vec![
                    format!("{kind} #{}", claim.key),
                    self.actor(debtor.owner),
                    self.actor(creditor.owner),
                    self.label(status),
                    self.money(balance, debtor.unit),
                ]);
            }

            pages.write(out, &rows)?;
        }

        if let Some(registers) = registers {
            let terms = &plan.market.institutions;
            let mut rows = Vec::new();

            for (i, line) in registers.lines.iter().enumerate() {
                let d = terms.desks[i];
                let debtor = &plan.accounts[terms.mandates[d.borrower as usize].account as usize];
                let lender = &plan.accounts[d.lender as usize];

                for loan in &line.loans {
                    if rows.len() == PAGE {
                        pages.write(out, &rows)?;

                        if !self.verbose {
                            return self.more(out);
                        }

                        rows.clear();
                    }

                    rows.push(vec![
                        format!("{} #{i}/{}", self.label(L::Loan), loan.serial),
                        self.actor(debtor.owner),
                        self.actor(lender.owner),
                        self.label(if loan.defaulted {
                            L::Defaulted
                        } else {
                            L::Active
                        }),
                        self.money(loan.principal, debtor.unit),
                    ]);
                }
            }

            if !rows.is_empty() {
                pages.write(out, &rows)?;
            }
        }

        Ok(())
    }

    fn state(&self, out: &mut impl Write) -> io::Result<()> {
        let run = self.report.run;
        let plan = self.plan();

        for (title, count) in [
            (L::State, plan.state_len()),
            (L::Processes, plan.processes.len()),
        ] {
            if count == 0 {
                continue;
            }

            self.section(out, title)?;

            for first in (0..count).step_by(PAGE) {
                if !self.verbose && first > 0 {
                    self.more(out)?;
                    break;
                }

                let range = first..(first + PAGE).min(count);

                let names = self.layout.names(
                    range.clone().map(|i| match title {
                        L::State => {
                            let (owner, s, _) = plan.state_info(i as u32);

                            format!("{}.{}", self.actor(owner), clean(&s.name))
                        }
                        _ => format!("{} #{}", self.actor(plan.processes[i].owner), plan.processes[i].key),
                    }),
                    4,
                );

                for (idx, i) in range.enumerate() {
                    let v = match title {
                        L::State => self.value(run.state()[i]),
                        _ => run.process(i as u32).unwrap().to_string(),
                    };

                    write!(out, "    ")?;
                    names.field(out, self.layout, 4, idx, v.width(), self.layout.paint.value(v))?;
                }
            }
        }

        Ok(())
    }

    fn evidence(&self, out: &mut impl Write) -> io::Result<()> {
        let run = self.report.run;
        let e = run.evidence();
        let r = run.realisation();

        self.section(out, L::Numerics)?;

        self.fields(
            out,
            &[
                (L::Seed, r.seed.to_string()),
                (L::Replicate, r.replicate.to_string()),
                (L::Group, r.group.to_string()),
                (L::AcceptedSteps, e.accepted_steps.to_string()),
                (L::RejectedSteps, e.rejected_steps.to_string()),
                (L::Trials, e.coordinate_trials.to_string()),
                (L::LocalError, e.max_local_error.to_string()),
                (L::Grid, e.monitored_on_grid.to_string()),
            ],
        )
    }
}
