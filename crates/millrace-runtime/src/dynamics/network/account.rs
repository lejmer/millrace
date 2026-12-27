//! Research projection from accepted postings. No inferred flows from
//! differences between snapshots. Title passes on fill. Cash settles later.
use super::super::Run;
use millrace_diagnostics::dynamics::Fault;
use millrace_markets::Decision;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StockFlow {
    pub opening: i128,
    pub produced: i128,
    pub consumed: i128,
    pub imports: i128,
    pub exports: i128,
    pub closing: i128,
}

impl StockFlow {
    fn transfer(&mut self, from: bool, to: bool, n: i64) {
        match (from, to) {
            (false, true) => self.imports += i128::from(n),
            (true, false) => self.exports += i128::from(n),
            _ => {}
        }
    }
}

impl Run<'_> {
    /// Membership is by position in one instrument. For a regional
    /// projection select all its domestic positions, including venues.
    pub fn stock_flow(&self, instrument: u32, positions: &[u32]) -> Result<StockFlow, Fault> {
        if !self.plan.trace {
            return Err(Fault::Access);
        }

        let p = &self.plan.market;

        if positions.is_empty() || instrument as usize >= p.instruments.len() {
            return Err(Fault::Missing);
        }

        let mut region = positions.to_vec();

        region.sort_unstable();

        if region.windows(2).any(|p| p[0] == p[1]) {
            return Err(Fault::Duplicate);
        }

        let member = |i| region.binary_search(&i).is_ok();
        let mut report = StockFlow::default();

        for &i in &region {
            let position = p.positions.get(i as usize).ok_or(Fault::Missing)?;

            if position.instrument != instrument {
                return Err(Fault::Instrument);
            }

            report.opening += i128::from(position.opening);
            report.closing += i128::from(self.data.resources.positions[i as usize].units);
        }

        for event in &self.data.market.events {
            match event.decision {
                Decision::Institution(receipt) if receipt.accepted => {
                    use millrace_symbols::institutions::Endpoint;

                    if let Endpoint::Hire(i) | Endpoint::Purchase(i) = receipt.endpoint
                        && member(p.institutions.shops[i as usize].position)
                    {
                        if matches!(receipt.endpoint, Endpoint::Hire(_)) {
                            report.produced += i128::from(receipt.quantity);
                        } else {
                            report.consumed += i128::from(receipt.quantity);
                        }
                    }
                }
                Decision::Supply { position, delta, accepted: true } if member(position) => {
                    if delta > 0 {
                        report.produced += i128::from(delta);
                    } else {
                        report.consumed -= i128::from(delta);
                    }
                }
                Decision::Move { from, to, quantity, accepted: true } => {
                    report.transfer(member(from), member(to), quantity)
                }
                Decision::Fill(i) => {
                    let t = &self.data.market.trades[i];
                    let slot = |i: u32| member(p.tickets[i as usize].position);

                    report.transfer(slot(t.sell), slot(t.buy), t.quantity);
                }
                _ => {}
            }
        }

        if report.opening + report.produced + report.imports - report.consumed - report.exports != report.closing {
            return Err(Fault::Invariant);
        }

        Ok(report)
    }
}
