use millrace_symbols::dynamics::Time;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum Fault {
    Missing,
    Duplicate,
    Access,
    Type,
    InvalidTime,
    Calendar,
    Conflict,
    Balance,
    Invariant,
    Exhausted,
    Feedback,
    Incompatible,
    Unresolved,
    Ordering,
    Numerical,
    Checkpoint,
    TradeArchive,
    ArchiveRetention,
    Revision,
    Late,
    Cancellation,
    Kernel,
    Provider,
    Instrument,
    PriceSource,
    ContractState,
    Quote,
    NoSolution,
    MultipleSolutions,
    SolverBudget,
    RowDimension,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Failure {
    pub fault: Fault,
    pub time: Time,
    pub route: Option<usize>,
    pub delivery: Option<u64>,
    pub link: Option<LinkSite>,
    pub sequence: u64,
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        Self {
            fault,
            time: Time::default(),
            route: None,
            delivery: None,
            link: None,
            sequence: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkSite {
    pub key: u64,
    pub source: u64,
    pub destination: u64,
}
