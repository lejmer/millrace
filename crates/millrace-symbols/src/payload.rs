//! The wire contract remains a sequence of typed values. Common schemas
//! occupy one inline cell and never allocate. Other layouts own a slice.
use crate::dynamics::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use smallvec::SmallVec;

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Payload {
    #[default]
    Empty,
    Scalar(Value),
    Accounts(u32, u32),
    CashRequest {
        generation: i64,
        unit: u32,
        minor: i64,
    },
    Contract(i64, i64),
    Payment {
        accepted: bool,
        unit: u32,
        minor: i64,
    },
    Trade {
        id: i64,
        accepted: bool,
        unit: u32,
        minor: i64,
    },
    Fields(Vec<Value>),
}

impl Payload {
    pub fn new() -> Self {
        Self::Empty
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Scalar(_) => 1,
            Self::Contract(..) | Self::CashRequest { .. } | Self::Accounts(..) | Self::Payment { .. } => 2,
            Self::Trade { .. } => 3,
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
            (Self::Scalar(v), 0) => Some(*v),
            (Self::Accounts(a, _), 0) | (Self::Accounts(_, a), 1) => Some(Value::Account(*a)),
            (Self::Trade { id, .. }, 0) => Some(Value::Int(*id)),
            (Self::Payment { accepted, .. }, 0) | (Self::Trade { accepted, .. }, 1) => Some(Value::Bool(*accepted)),
            (Self::Payment { minor, unit, .. }, 1) | (Self::Trade { minor, unit, .. }, 2) => {
                Some(Value::Money { minor: *minor, unit: *unit })
            }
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
        if let Self::Fields(values) = self {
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
    fn pack(values: SmallVec<[Value; 3]>) -> Self {
        match values.as_slice() {
            [] => Self::Empty,
            [v] => Self::Scalar(*v),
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
            _ => Self::Fields(values.into_vec()),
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
