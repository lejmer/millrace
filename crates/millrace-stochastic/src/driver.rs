use millrace_symbols::dynamics::{Coupling, Driver, Law, Realisation};
use num_rational::BigRational;
use num_traits::ToPrimitive;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha12Rng;
use rand_distr::{Distribution, Exp1, Poisson, StandardNormal};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RandomError {
    InvalidLaw,
    Unresolved,
    Incompatible,
    NonFinite,
    Budget,
}

/// Domain separation between event draws, paths, bridge innovations and hazards.
#[derive(Clone, Copy, Debug)]
pub struct Address {
    pub occurrence: u64,
    pub purpose: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    root: Realisation,
    key: u64,
    scope: u64,
    namespace: u64,
    component: Option<u64>,
}

impl Stream {
    pub fn new(driver: &Driver, root: Realisation) -> Self {
        match driver.coupling {
            Coupling::Shared(key) => Self { component: None, root, key, scope: 0, namespace: 1 },
            _ => Self {
                component: None,
                root,
                key: driver.key,
                scope: driver.scope,
                namespace: 0,
            },
        }
    }

    pub(crate) fn component(self, key: u64) -> Self {
        Self { component: Some(key), ..self }
    }

    pub(crate) fn generator(self, domain: u64, address: Address) -> ChaCha12Rng {
        let mut hash = Sha256::new();

        hash.update(b"millrace.chacha12.v1");

        for word in [
            self.root.seed,
            self.root.replicate,
            self.root.group,
            self.namespace,
            self.scope,
            self.key,
            domain,
            address.occurrence,
            address.purpose,
        ] {
            hash.update(word.to_le_bytes());
        }

        if let Some(component) = self.component {
            hash.update(component.to_le_bytes());
        }

        ChaCha12Rng::from_seed(hash.finalize().into())
    }

    /// One pinned permutation per simultaneous rank group. The caller
    /// sorts by stable request identity before drawing the permutation.
    pub fn venue_order<T>(
        root: Realisation,
        key: u64,
        at: millrace_symbols::dynamics::Time,
        rank: u32,
        items: &mut [T],
    ) {
        use rand::seq::SliceRandom;

        let stream = Self {
            root,
            key,
            namespace: 3,
            scope: u64::from(rank),
            component: None,
        };

        let address = Address { occurrence: at.tick, purpose: u64::from(at.batch) };

        items.shuffle(&mut stream.generator(1, address));
    }

    pub fn normal(self, address: Address) -> f64 {
        StandardNormal.sample(&mut self.generator(1, address))
    }

    pub fn exponential(self, occurrence: u64) -> f64 {
        Exp1.sample(&mut self.generator(2, Address { occurrence, purpose: 0 }))
    }

    pub fn open(self, address: Address) -> f64 {
        let k = self.generator(3, address).gen_range(1..DEN);

        k as f64 / DEN as f64
    }

    pub(crate) fn gaussian(self, domain: u64, address: Address, coupling: Coupling) -> f64 {
        let z: f64 = StandardNormal.sample(&mut self.generator(domain, address));

        if let Coupling::Gaussian { factor, loading } = coupling {
            let shared = Self { namespace: 2, key: factor, scope: 0, ..self };
            let common: f64 = StandardNormal.sample(&mut shared.generator(domain, address));

            loading * common + (1.0 - loading * loading).sqrt() * z
        } else {
            z
        }
    }
}

const DEN: u64 = 1 << 53;

fn interpolate(lower: f64, upper: f64, k: u64) -> Result<f64, RandomError> {
    if lower == 0.0 && upper == 1.0 {
        return Ok(k as f64 / DEN as f64);
    }

    // One nearest-even rounding even when upper-lower would overflow binary64.
    let lo = BigRational::from_float(lower).ok_or(RandomError::InvalidLaw)?;
    let hi = BigRational::from_float(upper).ok_or(RandomError::InvalidLaw)?;

    let value =
        (lo * num_bigint::BigInt::from(DEN - k) + hi * num_bigint::BigInt::from(k)) / num_bigint::BigInt::from(DEN);

    value.to_f64().ok_or(RandomError::NonFinite)
}

pub fn validate_uniform(lower: f64, upper: f64) -> Result<(), RandomError> {
    (lower < upper && interpolate(lower, upper, 1)? > lower && interpolate(lower, upper, DEN - 1)? < upper)
        .then_some(())
        .ok_or(RandomError::InvalidLaw)
}

pub fn validate(d: &Driver) -> Result<(), RandomError> {
    if d.version != 1 || d.name.is_empty() {
        return Err(RandomError::InvalidLaw);
    }

    if let Coupling::Gaussian { loading, .. } = d.coupling
        && (!(-1.0..=1.0).contains(&loading) || !matches!(d.law, Law::Normal { .. }))
    {
        return Err(RandomError::Incompatible);
    }

    let ok = match d.law {
        Law::UniformOpen { lower, upper } => return validate_uniform(lower, upper),
        Law::Normal { mean, deviation } => mean.is_finite() && deviation.is_finite() && deviation > 0.0,
        Law::Exponential { rate } => rate > 0.0 && rate.is_finite(),
        Law::Gamma { activity, scale } => activity > 0.0 && activity.is_finite() && scale > 0.0 && scale.is_finite(),
        Law::Poisson { mean } => mean > 0.0 && mean <= 1e12,
        Law::Recorded(x) => x.is_finite(),
        Law::Levy | Law::Unresolved => true,
    };

    ok.then_some(()).ok_or(RandomError::InvalidLaw)
}

pub fn sample(d: &Driver, root: Realisation, a: Address) -> Result<f64, RandomError> {
    validate(d)?;

    let s = Stream::new(d, root);

    let value = match d.law {
        Law::UniformOpen { lower, upper } => interpolate(lower, upper, s.generator(3, a).gen_range(1..DEN))?,
        Law::Normal { mean, deviation } => mean + deviation * s.gaussian(1, a, d.coupling),
        Law::Exponential { rate } => {
            let x: f64 = Exp1.sample(&mut s.generator(4, a));

            x / rate
        }
        Law::Poisson { mean } => Poisson::new(mean)
            .map_err(|_| RandomError::InvalidLaw)?
            .sample(&mut s.generator(5, a)),
        Law::Gamma { activity, scale } => rand_distr::Gamma::new(activity, scale)
            .map_err(|_| RandomError::InvalidLaw)?
            .sample(&mut s.generator(12, a)),
        Law::Recorded(value) => value,
        Law::Levy => return Err(RandomError::Incompatible),
        Law::Unresolved => return Err(RandomError::Unresolved),
    };

    value.is_finite().then_some(value).ok_or(RandomError::NonFinite)
}

impl Stream {
    /// A creation occasion is disjoint from all runtime drivers. Shared
    /// groups omit the member and inclusion, preserving the primitive stream.
    pub fn creation(root: Realisation, scope: u64, site: u64, shared: bool) -> Self {
        Self {
            root,
            scope,
            key: site,
            namespace: if shared {
                4
            } else {
                3
            },
            component: None,
        }
    }

    pub fn inclusive(self, key: u64, low: i64, high: i64) -> Result<i64, RandomError> {
        if high < low {
            return Err(RandomError::InvalidLaw);
        }

        Ok(self.generator(5, Address { occurrence: key, purpose: 0 }).gen_range(low..=high))
    }
}

impl Stream {
    pub fn occurrence(root: Realisation, scope: u64, key: u64, shared: bool) -> Self {
        Self {
            root,
            scope,
            key,
            namespace: if shared {
                6
            } else {
                5
            },
            component: None,
        }
    }

    pub fn threshold(root: Realisation, key: u64, ordinal: u64, shared: bool) -> f64 {
        Self {
            root,
            scope: 0,
            key,
            namespace: if shared {
                8
            } else {
                7
            },
            component: None,
        }
        .exponential(ordinal)
    }
}

impl Stream {
    /// One addressed primitive. Callers validate fixed bounds at binding.
    pub fn primitive(
        self,
        occurrence: u64,
        primitive: millrace_symbols::clocks::Primitive,
    ) -> Result<millrace_symbols::dynamics::Value, RandomError> {
        use millrace_symbols::{clocks::Primitive, dynamics::Value};

        let address = Address { occurrence, purpose: 0 };

        match primitive {
            Primitive::Open => Ok(Value::Real(self.open(address))),
            Primitive::Interval(low, high) => {
                interpolate(low, high, self.generator(3, address).gen_range(1..DEN)).map(Value::Real)
            }
            Primitive::Integer(a, b) => self.inclusive(occurrence, a, b).map(Value::Int),
        }
    }
}
