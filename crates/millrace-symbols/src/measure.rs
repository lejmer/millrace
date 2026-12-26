use std::{collections::BTreeMap, sync::Arc};

/// Unit identities include the defining module and canonical generic arguments.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Basis {
    pub identity: Arc<str>,
    pub dimension: Arc<str>,
    pub scale: u8,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Measure(pub Arc<BTreeMap<Basis, i64>>);

impl Measure {
    pub fn basis(unit: Basis) -> Self {
        Self(Arc::new(BTreeMap::from([(unit, 1)])))
    }

    pub fn product(&self, rhs: &Self, power: i64) -> Option<Self> {
        if power == 0 || rhs.0.is_empty() {
            return Some(self.clone());
        }

        if self.0.is_empty() && power == 1 {
            return Some(rhs.clone());
        }

        let mut map = (*self.0).clone();

        for (unit, n) in rhs.0.iter() {
            let p = map.get(unit).copied().unwrap_or(0).checked_add(n.checked_mul(power)?)?;

            if p == 0 {
                map.remove(unit);
            } else {
                map.insert(unit.clone(), p);
            }
        }

        Some(Self(Arc::new(map)))
    }

    pub fn scale(&self) -> Option<i64> {
        self.0
            .iter()
            .try_fold(0i64, |sum, (unit, p)| sum.checked_add(p.checked_mul(i64::from(unit.scale))?))
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Domain {
    Int,
    Rational,
    Real,
    ExactComplex,
    Complex,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Axis {
    Size(usize),
    Dynamic,
    Labels(Arc<[Basis]>),
}

impl Axis {
    pub fn size(&self) -> Option<usize> {
        match self {
            Self::Size(n) => Some(*n),
            Self::Dynamic => None,
            Self::Labels(a) => Some(a.len()),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Type {
    Bool,
    Number(Domain, Measure),
    Nominal(Arc<str>, Arc<[Type]>),
    Sequence(Arc<Type>),
    Pattern(Arc<[Type]>),
    Vector(Arc<Type>, Axis, bool),
    Matrix(Arc<Type>, Axis, Axis),
    Callable(Inputs, Arc<Type>),
    Unit(Basis),
    Axis(Axis),
}

impl Type {
    pub fn rate() -> Self {
        let second = Basis {
            identity: "std.time.second".into(),
            dimension: "Time".into(),
            scale: 0,
        };

        Self::Number(Domain::Real, Measure(Arc::new(BTreeMap::from([(second, -1)]))))
    }

    pub fn number(d: Domain) -> Self {
        Self::Number(d, Measure::default())
    }

    pub fn domain(&self) -> Option<Domain> {
        match self {
            Self::Number(d, _) => Some(*d),
            Self::Vector(t, ..) | Self::Matrix(t, ..) => t.domain(),
            Self::Pattern(ts) => ts.first()?.domain(),
            _ => None,
        }
    }

    pub fn element(&self, i: usize) -> Option<&Self> {
        if let Self::Pattern(ts) = self {
            ts.get(i)
        } else {
            Some(self)
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Unit(b) => b.identity.to_string(),
            Self::Nominal(s, _) => s.to_string(),
            Self::Number(d, u) if u.0.is_empty() => format!("{d:?}"),
            _ => format!("{self:?}"),
        }
    }
}

pub type Inputs = Arc<[(Arc<str>, Type, bool)]>;
