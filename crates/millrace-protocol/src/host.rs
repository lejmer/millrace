//! Host v1. The transport owns authentication, admission and durable state.
mod client;

pub use client::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const VERSION: u32 = 1;
pub const FRAME: usize = 8 << 20;
pub const PAGE: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request<'a> {
    pub v: u32,
    pub session: u64,
    pub retry: Option<String>,
    pub cancel_key: Option<String>,
    pub key: String,
    #[serde(borrow)]
    pub command: &'a serde_json::value::RawValue,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub revision: u32,
    pub run: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub uri: String,
    pub text: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Batch,
    Time,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    List,
    RecoveryStats,
    Grant {
        target: Target,
        // A missing actor must never silently widen a request to research access.
        #[serde(deserialize_with = "Option::deserialize")]
        actor: Option<u32>,
    },
    Revoke {
        session: u64,
    },
    Build {
        base: u32,
        files: Vec<Document>,
        manifest: Option<Value>,
    },
    Refactor {
        base: u32,
        files: Vec<Document>,
        manifest: Option<Value>,
        moves: std::collections::BTreeMap<String, String>,
    },
    Edit {
        base: u32,
        element: String,
        text: String,
    },
    StudyPlan {
        revision: u32,
        name: String,
        #[serde(default)]
        offset: usize,
    },
    Inspect {
        revision: u32,
    },
    Source {
        revision: u32,
        file: u32,
    },
    Locate {
        revision: u32,
        file: u32,
        line: u32,
        character: u32,
    },
    Study {
        revision: u32,
        name: String,
        steps: usize,
        #[serde(default)]
        offset: usize,
    },
    StudyInputs {
        revision: u32,
        name: String,
        steps: usize,
        #[serde(default)]
        offset: usize,
        inputs: Vec<(String, String)>,
    },
    CompareStudies {
        left: u32,
        right: u32,
        name: String,
        steps: usize,
    },
    Generate {
        revision: u32,
        name: String,
    },
    Research {
        revision: u32,
        job: Value,
    },
    Start {
        revision: u32,
    },
    Snapshot {
        target: Target,
    },
    Changes {
        target: Target,
        cursor: String,
    },
    Inbox {
        target: Target,
        route: u32,
        offset: usize,
    },
    Columns {
        target: Target,
        version: u64,
        offset: usize,
    },
    Series {
        target: Target,
        name: String,
        first: u64,
        periods: u32,
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        evidence_offset: usize,
        version: Option<u64>,
    },
    Trace {
        target: Target,
        offset: usize,
    },
    Explain {
        target: Target,
        index: usize,
    },
    Compare {
        left: Target,
        right: Target,
    },
    Control {
        target: Target,
        version: u64,
        action: Action,
    },
    Release {
        target: Target,
        version: u64,
    },
    Checkpoint {
        target: Target,
        version: u64,
    },
    Branch {
        target: Target,
        checkpoint: u64,
    },
    Audit {
        offset: usize,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Pause,
    Resume {
        through: u64,
        quantum: u32,
    },
    Continue {
        quantum: u32,
    },
    Step {
        through: u64,
        unit: Step,
    },
    Intervene {
        after: u64,
        changes: Vec<millrace_symbols::network::Change>,
    },
}

impl Command {
    pub fn audited(&self) -> bool {
        matches!(
            self,
            Self::Build { .. }
                | Self::Refactor { .. }
                | Self::Edit { .. }
                | Self::Start { .. }
                | Self::Control { .. }
                | Self::Release { .. }
                | Self::Checkpoint { .. }
                | Self::Branch { .. }
        )
    }
}
