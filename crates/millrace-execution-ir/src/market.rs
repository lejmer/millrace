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
    /// Validated service definitions shared across runs.
    pub institutions: millrace_symbols::institutions::Institutions,
    /// Dense venue to order book lookup, empty for standard clearing.
    pub books: Box<[Option<u32>]>,
    /// Bid and ask offsets in a single packed array of ticket slots.
    pub offsets: Box<[usize]>,
}

impl MarketPlan {
    pub fn book(&self, venue: u32) -> Option<&millrace_symbols::institutions::OrderBook> {
        self.books.get(venue as usize)?.map(|i| &self.institutions.books[i as usize])
    }

    pub fn live(&self, account: u32, tick: u64) -> bool {
        self.grants.get(account as usize).is_some_and(|g| g.live(tick))
    }
}
