//! Historical catalogue. Expression handles refer to the pinned source snapshot.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub revision: u64,
    pub target: String,
    pub category: String,
    pub statement: String,
    pub unit: String,
    pub rationale: String,
    pub origin: String,
    pub value: Content,
    pub start: u64,
    pub end: u64,
    pub available: u64,
    #[serde(default)]
    pub entity: Option<u64>,
    #[serde(default)]
    pub information: Option<u64>,
    #[serde(default)]
    pub private_to: Option<u64>,
    #[serde(default)]
    pub priority: u16,
    #[serde(default)]
    pub overrides: Vec<(String, u64)>,
    #[serde(default)]
    pub alternatives: Vec<i64>,
    #[serde(default)]
    pub calibration: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Validity on the knowledge timeline, independent of economic time.
    #[serde(default)]
    pub trust: Trust,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trust {
    pub expires: Option<u64>,
    pub withdrawn: Option<u64>,
    #[serde(default)]
    pub revisions: std::collections::BTreeMap<String, u64>,
}

impl Rule {
    pub fn usable_at(&self, known: u64) -> bool {
        self.value != Content::Unresolved
            && self.available <= known
            && self.trust.expires.is_none_or(|at| known < at)
            && self.trust.withdrawn.is_none_or(|at| known < at)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Integer(i64),
    Boolean(bool),
    Expression {
        file: u32,
        start: u64,
        end: u64,
    },
    Unresolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub observer: u64,
    pub entity: u64,
    pub information: u64,
    pub effective: u64,
    pub known: u64,
}
