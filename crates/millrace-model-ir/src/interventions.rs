//! Study edits are declarations. Compilation checks the resulting scenario.
use millrace_expression_ir::network::Response;
use millrace_symbols::dynamics::{Time, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Target {
    Deadline(u64),
    Input(u64),
    Fee(usize),
    Policy(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Edit {
    Deadline {
        event: u64,
        occurred: u64,
        at: Time,
    },
    Input {
        event: u64,
        value: Value,
    },
    Fee {
        venue: usize,
        per_lot: i64,
    },
    /// The new policy first applies after all batches at this tick.
    Respond {
        after: u64,
        policy: usize,
        response: Response,
    },
}

impl Edit {
    pub fn target(&self) -> Target {
        match *self {
            Self::Deadline { event, .. } => Target::Deadline(event),
            Self::Input { event, .. } => Target::Input(event),
            Self::Fee { venue, .. } => Target::Fee(venue),
            Self::Respond { policy, .. } => Target::Policy(policy),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub name: String,
    pub edits: Vec<Edit>,
    pub holds: Vec<Target>,
    /// Partition the changed targets of a joint intervention. Repeated
    /// scheduled replacements of one policy still have a single target.
    pub coupled: Vec<Vec<Target>>,
    /// None shares all original addresses. A distinct group redraws all.
    pub independent_group: Option<u64>,
}
