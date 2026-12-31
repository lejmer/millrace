//! The wire contract remains a sequence of typed values. Common schemas
//! occupy one inline cell and never allocate. Other layouts own a slice.
use crate::dynamics::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use smallvec::SmallVec;

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Payload {
    #[default]
    Empty,
    // Inline scalar variants avoid nesting a second tag around the widest value.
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
    Accounts(usize, usize),
    CashRequest {
        generation: i64,
        unit: usize,
        minor: i64,
    },
    Contract(i64, i64),
    Payment {
        accepted: bool,
        unit: usize,
        minor: i64,
    },
    Trade {
        id: i64,
        accepted: bool,
        unit: usize,
        minor: i64,
    },
    // Compact cases never narrow the wire format. Values outside
    // these ranges take the general Fields path without rounding.
    Shift {
        generation: i64,
        asset: usize,
        units: i64,
    },
    Priced {
        id: i64,
        price_first: bool,
        unit: u32,
        asset: u32,
        minor: i64,
        units: i32,
    },
    Order {
        generation: i32,
        buy: bool,
        unit: u32,
        asset: u32,
        units: i32,
        minor: i64,
    },
    Pair {
        generation: i32,
        unit: u32,
        asset: u32,
        bid: i32,
        ask: i32,
        depth: i32,
    },
    Fields(Vec<Value>),
}

impl Payload {
    pub fn new() -> Self {
        Self::Empty
    }

    pub fn scalar(value: Value) -> Self {
        match value {
            Value::Bool(value) => Self::Bool(value),
            Value::Int(value) => Self::Int(value),
            Value::Real(value) => Self::Real(value),
            Value::Ratio { numerator, denominator } => Self::Ratio { numerator, denominator },
            Value::Shares { asset, units } => Self::Shares { asset, units },
            Value::LotSize { asset, units } => Self::LotSize { asset, units },
            Value::Price { unit, asset, minor } => Self::Price { unit, asset, minor },
            Value::Money { unit, minor } => Self::Money { unit, minor },
            Value::Account(value) => Self::Account(value),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Bool(_)
            | Self::Int(_)
            | Self::Real(_)
            | Self::Ratio { .. }
            | Self::Shares { .. }
            | Self::LotSize { .. }
            | Self::Price { .. }
            | Self::Money { .. }
            | Self::Account(_) => 1,
            Self::Contract(..) | Self::CashRequest { .. } | Self::Accounts(..) | Self::Payment { .. } => 2,
            Self::Shift { .. } => 2,
            Self::Trade { .. } | Self::Priced { .. } => 3,
            Self::Order { .. } | Self::Pair { .. } => 4,
            Self::Fields(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<Value> {
        match (self, index) {
            (Self::Contract(g, _) | Self::CashRequest { generation: g, .. }, 0) => Some(Value::Int(*g)),
            (Self::Contract(_, serial), 1) => Some(Value::Int(*serial)),
            (Self::CashRequest { unit, minor, .. }, 1) => Some(Value::Money { unit: *unit, minor: *minor }),
            (Self::Bool(value), 0) => Some(Value::Bool(*value)),
            (Self::Int(value), 0) => Some(Value::Int(*value)),
            (Self::Real(value), 0) => Some(Value::Real(*value)),
            (Self::Ratio { numerator, denominator }, 0) => {
                Some(Value::Ratio { numerator: *numerator, denominator: *denominator })
            }
            (Self::Shares { asset, units }, 0) => Some(Value::Shares { asset: *asset, units: *units }),
            (Self::LotSize { asset, units }, 0) => Some(Value::LotSize { asset: *asset, units: *units }),
            (Self::Price { unit, asset, minor }, 0) => Some(Value::Price { unit: *unit, asset: *asset, minor: *minor }),
            (Self::Money { unit, minor }, 0) => Some(Value::Money { unit: *unit, minor: *minor }),
            (Self::Account(value), 0) => Some(Value::Account(*value)),
            (Self::Accounts(a, _), 0) | (Self::Accounts(_, a), 1) => Some(Value::Account(*a)),
            (Self::Trade { id, .. }, 0) => Some(Value::Int(*id)),
            (Self::Payment { accepted, .. }, 0) | (Self::Trade { accepted, .. }, 1) => Some(Value::Bool(*accepted)),
            (Self::Payment { minor, unit, .. }, 1) | (Self::Trade { minor, unit, .. }, 2) => {
                Some(Value::Money { minor: *minor, unit: *unit })
            }
            (Self::Shift { generation, .. }, 0) => Some(Value::Int(*generation)),
            (Self::Shift { asset, units, .. }, 1) => Some(Value::Shares { asset: *asset, units: *units }),
            (Self::Priced { id, .. }, 0) => Some(Value::Int(*id)),
            (Self::Priced { price_first, asset, units, unit, minor, .. }, i @ 1..=2) => {
                if (i == 1) == *price_first {
                    Some(Value::Price {
                        unit: *unit as usize,
                        asset: *asset as usize,
                        minor: *minor,
                    })
                } else {
                    Some(Value::Shares { asset: *asset as usize, units: i64::from(*units) })
                }
            }
            (Self::Pair { generation, .. } | Self::Order { generation, .. }, 0) => {
                Some(Value::Int(i64::from(*generation)))
            }
            (Self::Order { buy, .. }, 1) => Some(Value::Bool(*buy)),
            (Self::Order { asset, units, .. }, 2) | (Self::Pair { asset, depth: units, .. }, 3) => {
                Some(Value::Shares { asset: *asset as usize, units: i64::from(*units) })
            }
            (Self::Order { unit, asset, minor, .. }, 3) => Some(Value::Price {
                unit: *unit as usize,
                asset: *asset as usize,
                minor: *minor,
            }),
            (Self::Pair { unit, asset, bid, ask, .. }, i @ 1..=2) => Some(Value::Price {
                unit: *unit as usize,
                asset: *asset as usize,
                minor: i64::from(if i == 1 {
                    *bid
                } else {
                    *ask
                }),
            }),
            (Self::Fields(v), i) => v.get(i).copied(),
            _ => None,
        }
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = Value> + '_ {
        (0..self.len()).map(|i| self.get(i).expect("payload length matches its layout"))
    }

    pub fn from_slice(values: &[Value]) -> Self {
        values.iter().copied().collect()
    }

    pub fn push(&mut self, v: Value) {
        if let Self::Fields(values) = self
            && values.len() >= 4
        {
            values.push(v)
        } else {
            *self = self.iter().chain(std::iter::once(v)).collect();
        }
    }
}

impl FromIterator<Value> for Payload {
    fn from_iter<I: IntoIterator<Item = Value>>(it: I) -> Self {
        Self::pack(it.into_iter().collect())
    }
}

impl Payload {
    fn pack(values: SmallVec<[Value; 4]>) -> Self {
        match values.as_slice() {
            [] => Self::Empty,
            [v] => Self::scalar(*v),
            [Value::Int(g), Value::Int(serial)] => Self::Contract(*g, *serial),
            [Value::Int(generation), Value::Money { unit, minor }] => Self::CashRequest {
                generation: *generation,
                unit: *unit,
                minor: *minor,
            },
            [Value::Account(a), Value::Account(b)] => Self::Accounts(*a, *b),
            [Value::Bool(accepted), Value::Money { unit, minor }] => {
                Self::Payment { accepted: *accepted, unit: *unit, minor: *minor }
            }
            [
                Value::Int(id),
                Value::Bool(accepted),
                Value::Money { unit, minor },
            ] => Self::Trade {
                id: *id,
                accepted: *accepted,
                unit: *unit,
                minor: *minor,
            },
            [Value::Int(generation), Value::Shares { asset, units }] => Self::Shift {
                generation: *generation,
                asset: *asset,
                units: *units,
            },
            _ => Self::priced(&values).unwrap_or_else(|| Self::Fields(values.into_vec())),
        }
    }

    fn priced(values: &[Value]) -> Option<Self> {
        use Value::{Bool, Int, Price, Shares};

        match *values {
            [
                Int(id),
                Price { unit, asset, minor },
                Shares { asset: a, units },
            ]
            | [
                Int(id),
                Shares { asset: a, units },
                Price { unit, asset, minor },
            ] if asset == a => Some(Self::Priced {
                id,
                price_first: matches!(values[1], Price { .. }),
                unit: unit.try_into().ok()?,
                asset: asset.try_into().ok()?,
                minor,
                units: units.try_into().ok()?,
            }),
            [
                Int(g),
                Bool(buy),
                Shares { asset: a, units },
                Price { unit, asset, minor },
            ] if asset == a => Some(Self::Order {
                generation: g.try_into().ok()?,
                buy,
                unit: unit.try_into().ok()?,
                asset: asset.try_into().ok()?,
                units: units.try_into().ok()?,
                minor,
            }),
            [
                Int(g),
                Price { unit, asset, minor: bid },
                Price { unit: u, asset: a, minor: ask },
                Shares { asset: b, units },
            ] if unit == u && asset == a && asset == b => Some(Self::Pair {
                generation: g.try_into().ok()?,
                unit: unit.try_into().ok()?,
                asset: asset.try_into().ok()?,
                bid: bid.try_into().ok()?,
                ask: ask.try_into().ok()?,
                depth: units.try_into().ok()?,
            }),
            _ => None,
        }
    }
}

impl Serialize for Payload {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Payload {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        SmallVec::deserialize(d).map(Self::pack)
    }
}
