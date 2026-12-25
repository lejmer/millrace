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
    pub route: Option<u32>,
    pub delivery: Option<u64>,
    pub sequence: u64,
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        Self {
            fault,
            time: Time::default(),
            route: None,
            delivery: None,
            sequence: 0,
        }
    }
}
