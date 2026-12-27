//! One-shot progress events shared by non-interactive clients. The
//! persistent host protocol retains its own framing and authority.
use serde::Serialize;

pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Formatting,
    Packaging,
    Generating,
    Verifying,
    Compiling,
    Checking,
    Evaluating,
    Inspecting,
    Binding,
    Preparing,
    Running,
    Deriving,
    Searching,
    Testing,
    Comparing,
    Restoring,
    Saving,
}

#[derive(Clone, Copy, Serialize)]
#[serde(tag = "unit", rename_all = "snake_case")]
pub enum Count {
    Files {
        completed: usize,
        total: usize,
    },
    Simulation {
        tick: u64,
        through: u64,
        transitions: u64,
    },
    Cases {
        completed: usize,
        total: Option<usize>,
    },
    Branches {
        visited: usize,
        supports: usize,
    },
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event<'a> {
    Started {
        command: &'a str,
        name: &'a str,
    },
    Phase {
        phase: Phase,
        subject: &'a str,
    },
    Progress {
        phase: Phase,
        #[serde(flatten)]
        count: Count,
    },
    Finished {
        success: bool,
        elapsed_ns: u128,
    },
}

#[derive(Serialize)]
pub struct Frame<'a> {
    pub v: u32,
    #[serde(flatten)]
    pub payload: Event<'a>,
}
