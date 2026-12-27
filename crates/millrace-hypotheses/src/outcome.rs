//! Classification of study evidence, independent of how it is presented.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Empty,
    Open,
    Records,
    Entailed,
    Refuted,
    Derived,
    Partial,
    Supports,
}

impl Outcome {
    pub fn inconclusive(self) -> bool {
        matches!(self, Self::Empty | Self::Open | Self::Partial)
    }
}
