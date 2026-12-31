//! Units, institutional authorities and rule signatures shared across compiler stages.
use crate::dynamics::CancellationRule;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub serial: u64,
    pub scope: u64,
    pub owner: usize,
    pub unit: usize,
    pub from: u64,
    pub until: u64,
}

impl Grant {
    pub fn live(self, tick: u64) -> bool {
        self.from <= tick && tick < self.until
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub name: String,
    pub version: u32,
    pub scope: u64,
    pub issues: Vec<Grant>,
}

impl Provider {
    /// Issue one local handle per account under this manifest's scope.
    pub fn issue(scope: u64, accounts: &[crate::dynamics::Account]) -> Self {
        Self {
            name: "std.finance.Account".into(),
            version: 1,
            scope,
            issues: accounts
                .iter()
                .enumerate()
                .map(|(i, a)| Grant {
                    serial: i as u64,
                    scope,
                    owner: a.owner,
                    unit: a.unit,
                    from: 0,
                    until: u64::MAX,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instrument {
    pub asset: usize,
    pub issuer: usize,
    pub unit: usize,
    pub increment: i64,
    pub multiplier: i64,
    pub mark: i64,
    /// Optional independent transaction price for a replay-only instrument.
    pub price_feed: Option<usize>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub instrument: usize,
    pub account: usize,
    pub opening: i64,
    pub fill: Option<usize>,
    pub report: Option<usize>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Netting {
    Gross,
    Multilateral,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Venue {
    pub operator: usize,
    pub instrument: usize,
    pub fee_account: usize,
    pub fee_per_lot: i64,
    pub collateral_per_lot: i64,
    pub tick: i64,
    pub lot: i64,
    pub sessions: Vec<(u64, u64)>,
    pub tie: CancellationRule,
    pub clearing_route: usize,
    pub settlement_delay: u64,
    pub disclosure_delay: u64,
    pub netting: Netting,
    /// A joint price and quantity replaces continuous matching at this venue.
    pub auction: Option<usize>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub key: u64,
    pub venue: usize,
    pub position: usize,
    pub side: Side,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub dealer: usize,
    pub base_account: usize,
    pub terms_account: usize,
    pub base: usize,
    pub terms: usize,
    pub numerator: i64,
    pub denominator: i64,
    pub increment: i64,
    pub from: u64,
    pub until: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Relation {
    Equal,
    AtMost,
    AtLeast,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Selection {
    Unique,
    LexicographicMin,
    LexicographicMax,
    Any,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unknown {
    pub name: String,
    pub unit: crate::dynamics::Kind,
    pub lower: i64,
    pub upper: i64,
    pub step: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoefficientUnit {
    pub variable: usize,
    pub numerator: crate::dynamics::Kind,
    pub denominator: crate::dynamics::Kind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    /// Unit of the entire row, including the right side.
    pub unit: crate::dynamics::Kind,
    /// Omitted coefficients are dimensionless integers.
    #[serde(default)]
    pub coefficient_units: Vec<CoefficientUnit>,
    pub terms: Vec<(usize, i64)>,
    pub relation: Relation,
    pub rhs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointProblem {
    pub owner: usize,
    pub variables: Vec<Unknown>,
    pub constraints: Vec<Constraint>,
    pub selection: Selection,
    pub budget: u64,
    /// Only Any permits a validated alternative after budget exhaustion.
    pub fallback: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Service {
    Interest {
        basis_points: u32,
    },
    Repay,
    Default,
    Recover,
    WriteOff,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ResourceChange {
    Issue,
    Retire,
}
