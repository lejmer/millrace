use millrace_symbols::market::{Instrument, JointProblem, Position, Provider, Quote, Ticket, Venue};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MarketIr {
    pub provider: Option<Provider>,
    pub instruments: Vec<Instrument>,
    pub positions: Vec<Position>,
    pub quotes: Vec<Quote>,
    pub venues: Vec<Venue>,
    pub tickets: Vec<Ticket>,
    pub problems: Vec<JointProblem>,
    pub institutions: millrace_symbols::institutions::Institutions,
}
