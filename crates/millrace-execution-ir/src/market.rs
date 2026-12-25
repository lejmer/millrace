use millrace_symbols::market::{Grant, Instrument, JointProblem, Position, Quote, Ticket, Venue};

#[derive(Debug)]
pub struct MarketPlan {
    pub grants: Box<[Grant]>,
    pub instruments: Box<[Instrument]>,
    pub positions: Box<[Position]>,
    pub quotes: Box<[Quote]>,
    pub venues: Box<[Venue]>,
    pub tickets: Box<[Ticket]>,
    pub problems: Box<[JointProblem]>,
    pub auctions: Box<[Option<u32>]>,
    /// Bid and ask offsets in a single packed array of ticket slots.
    pub offsets: Box<[usize]>,
}

impl MarketPlan {
    pub fn live(&self, account: u32, tick: u64) -> bool {
        self.grants.get(account as usize).is_some_and(|g| g.live(tick))
    }
}
