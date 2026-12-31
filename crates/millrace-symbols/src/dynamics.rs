//! Wire-independent identities and physical boundary types for evolving systems.
pub use crate::payload::Payload;

mod evolution;

pub use evolution::{Quantization, TimeChange};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Time {
    pub tick: u64,
    #[serde(default)]
    pub batch: u64,
}

impl Time {
    pub const fn new(tick: u64, batch: u64) -> Self {
        Self { tick, batch }
    }

    pub fn after(self, delay: u64) -> Option<Self> {
        if delay == 0 {
            Some(Self::new(self.tick, self.batch.checked_add(1)?))
        } else {
            Some(Self::new(self.tick.checked_add(delay).filter(|&t| t <= i64::MAX as u64)?, 0))
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Bool,
    Int,
    Real,
    Ratio,
    Shares(usize),
    LotSize(usize),
    Price {
        unit: usize,
        asset: usize,
    },
    Money(usize),
    Account(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Real(f64),
    Ratio {
        numerator: i64,
        denominator: i64,
    },
    Shares {
        asset: usize,
        units: i64,
    },
    LotSize {
        asset: usize,
        units: i64,
    },
    Price {
        unit: usize,
        asset: usize,
        minor: i64,
    },
    Money {
        unit: usize,
        minor: i64,
    },
    Account(usize),
}

impl Value {
    pub fn kind(self, accounts: &[Account]) -> Option<Kind> {
        Some(match self {
            Self::Bool(_) => Kind::Bool,
            Self::Int(_) => Kind::Int,
            Self::Ratio { denominator, .. } => {
                if denominator > 0 {
                    Kind::Ratio
                } else {
                    return None;
                }
            }
            Self::Shares { asset, .. } => Kind::Shares(asset),
            Self::LotSize { asset, units } => {
                if units > 0 {
                    Kind::LotSize(asset)
                } else {
                    return None;
                }
            }
            Self::Price { asset, unit, minor } => {
                if minor > 0 {
                    Kind::Price { asset, unit }
                } else {
                    return None;
                }
            }
            Self::Real(x) if x.is_finite() => Kind::Real,
            Self::Real(_) => return None,
            Self::Money { unit, .. } => Kind::Money(unit),
            Self::Account(id) => Kind::Account(accounts.get(id)?.unit),
        })
    }

    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        match (self, rhs) {
            (Self::Int(a), Self::Int(b)) => Some(Self::Int(a.checked_add(b)?)),
            (Self::Real(a), Self::Real(b)) if (a + b).is_finite() => Some(Self::Real(a + b)),
            (Self::Money { unit, minor }, Self::Money { unit: u, minor: n }) if u == unit => {
                Some(Self::Money { unit, minor: minor.checked_add(n)? })
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub owner: usize,
    pub unit: usize,
    pub opening: i64,
    #[serde(default)]
    pub delegates: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub owner: usize,
    pub name: String,
    pub initial: Value,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum Law {
    UniformOpen {
        lower: f64,
        upper: f64,
    },
    Normal {
        mean: f64,
        deviation: f64,
    },
    Exponential {
        rate: f64,
    },
    Poisson {
        mean: f64,
    },
    Gamma {
        activity: f64,
        scale: f64,
    },
    /// The jump measure and continuous coefficients are pinned by the process.
    Levy,
    Recorded(f64),
    Unresolved,
}

/// A factor and the residual stream are independent. Shared scope is explicit.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum Coupling {
    Independent,
    Shared(u64),
    Gaussian {
        factor: u64,
        loading: f64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Driver {
    /// Stable stochastic namespace, independent of the owner slot.
    #[serde(default)]
    pub scope: u64,
    pub name: String,
    pub owner: usize,
    pub key: u64,
    pub version: u32,
    pub law: Law,
    pub coupling: Coupling,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Realisation {
    pub seed: u64,
    pub replicate: u64,
    pub group: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Integral {
    Ito,
    Stratonovich,
    Pathwise,
    Custom(u64),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum Dynamics {
    /// dx/dt = intercept + slope*x + sum(c_j*x_j)
    Affine {
        intercept: f64,
        slope: f64,
    },
    Diffusion {
        drift: f64,
        volatility: f64,
        geometric: bool,
    },
    CompoundPoisson {
        intensity: f64,
        jump: f64,
        drift: f64,
    },
    /// A gamma subordinator with shape per second and scale.
    Gamma {
        activity: f64,
        scale: f64,
    },
    /// Lévy triplet under truncation x * 1(|x| <= 1). The small-jump
    /// variance is per second below cutoff, either omitted or matched by Brownian noise.
    Levy {
        drift: f64,
        volatility: f64,
        cutoff: f64,
        small_variance: f64,
        gaussian_tail: bool,
    },
    Hazard {
        intensity: f64,
        threshold: Option<f64>,
    },
    Custom {
        law: u64,
        version: u32,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Method {
    Linear,
    AdaptiveHeun,
    EulerMaruyama,
    StochasticHeun,
    Increments,
    IntegratedHazard,
    Custom {
        id: u64,
        version: u32,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Direction {
    Rising,
    Falling,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    pub level: f64,
    pub direction: Direction,
    pub inclusive: bool,
    pub initially_active: bool,
    pub rearm: bool,
    pub route: usize,
    pub batch: u64,
}

impl Guard {
    pub fn active(self, x: f64) -> bool {
        let v = match self.direction {
            Direction::Rising => x - self.level,
            Direction::Falling => self.level - x,
        };

        v > 0.0 || self.inclusive && v == 0.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JumpBin {
    pub key: u64,
    pub size: f64,
    pub intensity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Process {
    pub key: u64,
    #[serde(default)]
    pub clock: Option<TimeChange>,
    #[serde(default)]
    pub jumps: Vec<JumpBin>,
    pub owner: usize,
    pub initial: f64,
    pub dynamics: Dynamics,
    pub method: Method,
    pub integral: Integral,
    pub driver: Option<usize>,
    pub tolerance: f64,
    pub max_step: u64,
    #[serde(default)]
    pub links: Vec<(usize, f64)>,
    pub guard: Option<Guard>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub enum CancellationRule {
    #[default]
    RejectTie,
    CancelFirst,
    ExecuteFirst,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claim {
    pub key: u64,
    pub from: usize,
    pub to: usize,
    pub amount: i64,
    pub loan: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub id: u64,
    pub occurrence: u64,
    pub revision: u64,
    pub route: usize,
    pub occurred: u64,
    pub at: Time,
    pub precedence: Option<usize>,
    #[serde(default)]
    pub fields: Payload,
}

/// Disjoint wire identities for manifest events, expanded calendar dates
/// and deliveries created during execution. Offsets are local to each range.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryOrigin {
    Input,
    Calendar,
    Generated,
}

impl DeliveryOrigin {
    pub const CALENDAR_START: u64 = 1 << 62;
    pub const GENERATED_START: u64 = 1 << 63;

    pub fn classify(id: u64) -> (Self, u64) {
        if id >= Self::GENERATED_START {
            (Self::Generated, id - Self::GENERATED_START)
        } else if id >= Self::CALENDAR_START {
            (Self::Calendar, id - Self::CALENDAR_START)
        } else {
            (Self::Input, id)
        }
    }
}

/// A dense default domain costs one count. Imported keys are canonicalised
/// once at selection, and never identify members by their storage position.
#[derive(Clone, Debug, Serialize)]
pub struct MemberDomain {
    pub count: usize,
    pub keys: Vec<u64>,
}

impl MemberDomain {
    pub fn key(&self, lane: usize) -> u64 {
        if self.keys.is_empty() {
            lane as u64
        } else {
            self.keys[lane]
        }
    }

    pub fn lane(&self, key: u64) -> Option<usize> {
        if self.keys.is_empty() {
            return (key < self.count as u64).then_some(key as usize);
        }

        self.keys.binary_search(&key).ok()
    }
}
