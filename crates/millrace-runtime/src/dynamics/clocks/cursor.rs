//! A hazard anchor changes only at an actual discontinuity or occurrence.
//! In particular solver substeps and horizon cuts do not round the residual.
use super::*;

const LIMIT: u64 = i64::MAX as u64;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(in crate::dynamics) struct Cursor {
    pub ordinal: u64,
    pub next: Option<u64>,
    anchor: u64,
    remaining: f64,
    pub(super) rate: f64,
}

impl Cursor {
    pub(super) fn new(start: u64) -> Self {
        Self {
            ordinal: 0,
            anchor: start,
            remaining: 0.,
            rate: 0.,
            next: None,
        }
    }

    fn elapsed(&self, tick: u64, hz: u32) -> f64 {
        // Multiply integral ticks first. Rounding seconds first would put
        // a threshold of 29 at rate 100 one tick late on a 100 Hz grid.
        let dt = (tick - self.anchor) as f64;
        let scaled = self.rate * dt;

        if scaled.is_finite() {
            scaled / f64::from(hz)
        } else {
            self.rate * (dt / f64::from(hz))
        }
    }

    /// Find the first representable crossing, including an exact grid tie.
    /// Check the quotient against the same arithmetic used during integration.
    fn crossing(&self, hz: u32) -> Option<u64> {
        if self.rate == 0. {
            return None;
        }

        let delta = (self.remaining / self.rate * f64::from(hz)).ceil() as u64;
        let guess = self.anchor.saturating_add(delta.max(1)).min(LIMIT);
        let reached = |tick| self.elapsed(tick, hz) >= self.remaining;

        if !reached(guess) && (guess == LIMIT || !reached(LIMIT)) {
            return None;
        }

        if guess > self.anchor && reached(guess) && !reached(guess - 1) {
            return Some(guess);
        }

        let (mut lo, mut hi) = (self.anchor, LIMIT);

        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;

            if reached(mid) {
                hi = mid
            } else {
                lo = mid
            }
        }

        Some(hi)
    }

    pub(super) fn predict(&self, c: &Clock, hz: u32) -> Option<u64> {
        let tick = match &c.source {
            Source::Listed(times) => *times.get(usize::try_from(self.ordinal).ok()?)?,
            Source::Periodic { first, period } => first.checked_add(period.checked_mul(self.ordinal)?)?,
            Source::Hazard { .. } => self.crossing(hz)?,
        };

        (tick <= LIMIT && c.stop_before.is_none_or(|t| tick < t)).then_some(tick)
    }

    pub(super) fn validate(&self, c: &Clock, p: &DynamicPlan, d: &Snapshot) -> bool {
        self.anchor >= p.start
            && self.anchor <= d.tick
            && self.rate.is_finite()
            && self.rate >= 0.
            && self.remaining.is_finite()
            && match &c.source {
                Source::Hazard { .. } => self.remaining > 0.,
                Source::Listed(times) => self.ordinal <= times.len() as u64 && self.rate == 0. && self.remaining == 0.,
                Source::Periodic { .. } => self.rate == 0. && self.remaining == 0.,
            }
            && self.next == self.predict(c, p.hz)
            && self.next.is_none_or(|t| t >= d.tick && Some(Time::new(t, 0)) > d.last)
    }

    pub(super) fn initialise(&mut self, ctx: &Context, rate: f64) -> Result<(), Fault> {
        if matches!(ctx.template.clock.source, Source::Hazard { .. }) {
            self.remaining = ctx.threshold(0)?;
            self.rate = rate;
        }

        self.next = self.predict(&ctx.template.clock, ctx.plan.hz);

        Ok(())
    }

    pub(super) fn reprice(&mut self, ctx: &Context, rate: f64) -> Result<(), Fault> {
        if self.rate != rate {
            self.remaining -= self.elapsed(ctx.data.tick, ctx.plan.hz);

            if self.remaining <= 0. {
                return Err(Fault::Numerical);
            }

            self.anchor = ctx.data.tick;
            self.rate = rate;
            self.next = self.predict(&ctx.template.clock, ctx.plan.hz);
        }

        Ok(())
    }

    /// One grid tick may contain several ideal arrivals. Keep the overshoot.
    pub(super) fn fire(&mut self, ctx: &Context) -> Result<(), Fault> {
        let c = &ctx.template.clock;
        let tick = ctx.data.tick;
        let hz = ctx.plan.hz;
        let first = self.ordinal;
        let hazard = matches!(c.source, Source::Hazard { .. });

        if hazard {
            self.remaining -= self.elapsed(tick, hz);
            self.anchor = tick;

            if !self.remaining.is_finite() {
                return Err(Fault::Numerical);
            }
        }

        loop {
            if self.ordinal - first >= u64::from(c.budget) {
                return Err(Fault::Exhausted);
            }

            self.ordinal = self.ordinal.checked_add(1).ok_or(Fault::Exhausted)?;

            if hazard {
                self.remaining += ctx.threshold(self.ordinal)?;

                if self.remaining <= 0. {
                    continue;
                }
            }

            self.next = self.predict(c, hz);

            if self.next != Some(tick) {
                return Ok(());
            }
        }
    }
}
