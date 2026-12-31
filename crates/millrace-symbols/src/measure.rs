use crate::UnitPower;
use std::{collections::BTreeMap, sync::Arc};

/// Unit identities include the defining module and canonical generic arguments.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Basis {
    pub identity: Arc<str>,
    pub dimension: Arc<str>,
    pub scale: u8,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Measure(pub Arc<BTreeMap<Basis, UnitPower>>);

impl Measure {
    pub fn basis(unit: Basis) -> Self {
        Self(Arc::new(BTreeMap::from([(unit, UnitPower::ONE)])))
    }

    pub fn product(&self, rhs: &Self, power: impl Into<UnitPower>) -> Option<Self> {
        self.combine(rhs, power.into(), false)
    }

    pub fn quotient(&self, rhs: &Self, power: impl Into<UnitPower>) -> Option<Self> {
        self.combine(rhs, power.into(), true)
    }

    fn combine(&self, rhs: &Self, power: UnitPower, divide: bool) -> Option<Self> {
        if power.numerator() == 0 || rhs.0.is_empty() {
            return Some(self.clone());
        }

        if !divide && self.0.is_empty() {
            return rhs.raised(power);
        }

        let mut map = (*self.0).clone();

        for (unit, n) in rhs.0.iter() {
            let term = n.checked_mul(power).ok()?;

            // Subtract directly. Negating the minimum numerator could
            // overflow even when two identical powers cancel exactly.
            let prior = map.get(unit).copied().unwrap_or_else(|| 0.into());

            let next = if divide {
                prior.checked_sub(term)
            } else {
                prior.checked_add(term)
            }
            .ok()?;

            if next.numerator() == 0 {
                map.remove(unit);
            } else {
                map.insert(unit.clone(), next);
            }
        }

        Some(Self(Arc::new(map)))
    }

    pub fn raised(&self, power: UnitPower) -> Option<Self> {
        if power == UnitPower::ONE || self.0.is_empty() {
            return Some(self.clone());
        }

        if power.numerator() == 0 {
            return Some(Self::default());
        }

        let mut map = (*self.0).clone();

        for p in map.values_mut() {
            *p = p.checked_mul(power).ok()?;
        }

        Some(Self(Arc::new(map)))
    }

    pub fn scale_power(&self) -> Option<UnitPower> {
        self.0
            .iter()
            .filter(|(unit, _)| unit.scale != 0)
            .try_fold(UnitPower::from(0), |sum, (unit, p)| {
                sum.checked_add(p.checked_mul(i64::from(unit.scale).into()).ok()?).ok()
            })
    }

    pub fn scale(&self) -> Option<i64> {
        self.scale_power()?.as_integer()
    }

    /// The scale applies to the whole literal. Zero stays exact even
    /// when a fractional decimal scale would require an irrational factor.
    pub fn literal_scale(&self, text: &str) -> Option<i64> {
        self.scale()
            .or_else(|| text.bytes().all(|b| matches!(b, b'0' | b'_' | b'.')).then_some(0))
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
    Space(Arc<CoordinateSpace>),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CoordinateSpace {
    Extent(Arc<str>, usize),
    Labelled(Arc<str>, Arc<[Basis]>),
}

impl Axis {
    pub fn labels(&self) -> Option<&[Basis]> {
        match self {
            Self::Space(space) => match &**space {
                CoordinateSpace::Labelled(_, labels) => Some(labels),
                CoordinateSpace::Extent(..) => None,
            },
            _ => None,
        }
    }

    pub fn size(&self) -> Option<usize> {
        match self {
            Self::Size(n) => Some(*n),
            Self::Dynamic => None,
            Self::Space(space) => Some(match &**space {
                CoordinateSpace::Labelled(_, labels) => labels.len(),
                CoordinateSpace::Extent(_, size) => *size,
            }),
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
    Model(Inputs, Arc<Type>),
    Tuple(Arc<[Type]>),
    Unit(Basis),
    UnitExpression(Measure),
    Point(Arc<AffinePoint>),
    Axis(Axis),
    Enum(Arc<Enumeration>),
    Nullable(Arc<Type>),
    /// A substitution for a dataset parameter. Never a value on its own.
    Schema(Arc<Schema>),
    View(Arc<Schema>),
}

/// Only immutable type information belongs here. The observer, snapshot
/// and access restrictions belong to the value supplied at preparation.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Schema {
    pub identity: Option<Arc<str>>,
    pub arguments: Arc<[Type]>,
    pub payload: Type,
}

impl Schema {
    pub fn structural(payload: Type) -> Self {
        Self { identity: None, arguments: Arc::default(), payload }
    }

    pub fn accepts(&self, source: &Self) -> bool {
        if self.identity.is_none() {
            self.payload == source.payload
        } else {
            self == source
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Enumeration {
    pub identity: Arc<str>,
    pub variants: BTreeMap<Arc<str>, Arc<Variant>>,
}

/// Shared by all occurrences of the same enum member in a compilation.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Variant {
    pub owner: Arc<str>,
    pub label: Arc<str>,
    pub code: usize,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AffinePoint {
    pub identity: Arc<str>,
    pub arguments: Arc<[Type]>,
    pub displacement: Type,
}

impl Type {
    /// Affine coordinates require a statically constructible zero.
    pub fn displacement(&self) -> bool {
        match self {
            Self::Number(Domain::Int | Domain::Rational | Domain::Real, _) => true,
            Self::Vector(element, axis, false) => {
                axis.size().is_some()
                    && matches!(element.as_ref(), Self::Number(Domain::Int | Domain::Rational | Domain::Real, _))
            }
            _ => false,
        }
    }

    pub fn unit_expression(measure: Measure) -> Self {
        if measure.0.len() == 1
            && let Some((b, &UnitPower::ONE)) = measure.0.first_key_value()
        {
            return Self::Unit(b.clone());
        }

        Self::UnitExpression(measure)
    }

    fn second() -> Basis {
        Basis {
            identity: crate::known::names::SECOND.into(),
            dimension: crate::known::names::TIME.into(),
            scale: 0,
        }
    }

    pub fn duration() -> Self {
        Self::Number(Domain::Rational, Measure::basis(Self::second()))
    }

    pub fn rate() -> Self {
        let second = Self::second();

        Self::Number(Domain::Real, Measure(Arc::new(BTreeMap::from([(second, (-1).into())]))))
    }

    pub fn number(d: Domain) -> Self {
        Self::Number(d, Measure::default())
    }

    /// Numeric representation used by the VM after checking affine operations.
    pub fn storage_domain(&self) -> Option<Domain> {
        match self {
            Self::Point(p) => p.displacement.domain(),
            _ => self.domain(),
        }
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
            Self::Nullable(inner) => format!("{}?", inner.label()),
            Self::Enum(e) => e.identity.to_string(),
            Self::Number(d, u) if u.0.is_empty() => format!("{d:?}"),
            _ => format!("{self:?}"),
        }
    }
}

pub type Inputs = Arc<[(Arc<str>, Type, bool)]>;
