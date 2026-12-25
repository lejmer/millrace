use crate::{ArithmeticError, Rational as Q};
use millrace_symbols::Domain as D;
use num_rational::BigRational;
use num_traits::ToPrimitive;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Int(i64),
    Ratio(Q),
    Real(f64),
    ExactComplex(Q, Q),
    Complex(f64, f64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Arithmetic(ArithmeticError),
    Domain,
    Shape,
    Index,
    Limit,
    Rank,
    Accuracy,
    Column(usize),
    Component {
        row: usize,
        col: usize,
        k: Option<usize>,
        reason: ArithmeticError,
    },
}
impl From<ArithmeticError> for Fault {
    fn from(e: ArithmeticError) -> Self {
        Self::Arithmetic(e)
    }
}
pub(crate) type Checked<T> = Result<T, Fault>;
fn finite(x: f64) -> Checked<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(ArithmeticError::Overflow.into())
    }
}
fn ordered(a: f64, b: f64, op: &str) -> Checked<f64> {
    finite(a)?;
    finite(b)?;
    finite(match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" if b == 0. => return Err(ArithmeticError::DivisionByZero.into()),
        "/" => a / b,
        "^" => a.powf(b),
        _ => return Err(Fault::Domain),
    })
}
fn exact(a: Q, b: Q, op: &str) -> Checked<Q> {
    Ok(match op {
        "+" => a.checked_add(b),
        "-" => a.checked_sub(b),
        "*" => a.checked_mul(b),
        "/" => a.checked_div(b),
        _ => return Err(Fault::Domain),
    }?)
}
fn complex<T: Copy>(
    a: T,
    b: T,
    c: T,
    d: T,
    op: &str,
    calc: fn(T, T, &str) -> Checked<T>,
) -> Checked<(T, T)> {
    let f = calc;
    Ok(match op {
        "+" | "-" => (f(a, c, op)?, f(b, d, op)?),
        "*" => (
            f(f(a, c, "*")?, f(b, d, "*")?, "-")?,
            f(f(a, d, "*")?, f(b, c, "*")?, "+")?,
        ),
        "/" => {
            let q = f(f(c, c, "*")?, f(d, d, "*")?, "+")?;
            (
                f(f(f(a, c, "*")?, f(b, d, "*")?, "+")?, q, "/")?,
                f(f(f(b, c, "*")?, f(a, d, "*")?, "-")?, q, "/")?,
            )
        }
        _ => return Err(Fault::Domain),
    })
}
impl Number {
    pub fn domain(self) -> D {
        match self {
            Self::Int(_) => D::Int,
            Self::Ratio(_) => D::Rational,
            Self::Real(_) => D::Real,
            Self::ExactComplex(..) => D::ExactComplex,
            Self::Complex(..) => D::Complex,
        }
    }
    pub fn small(d: D, x: i64) -> Self {
        match d {
            D::Int => Self::Int(x),
            D::Rational => Self::Ratio(x.into()),
            D::Real => Self::Real(x as f64),
            D::ExactComplex => Self::ExactComplex(x.into(), 0.into()),
            D::Complex => Self::Complex(x as f64, 0.),
        }
    }
    pub fn to_real(self) -> Checked<Self> {
        match self {
            Self::Int(i) => Ok(Self::Real(i as f64)),
            Self::Ratio(q) => Ok(Self::Real(
                BigRational::new(q.numerator().into(), q.denominator().into())
                    .to_f64()
                    .ok_or(Fault::Domain)?,
            )),
            _ => Err(Fault::Domain),
        }
    }
    pub fn compare(self, b: Self) -> Checked<Ordering> {
        match (self, b) {
            (Self::Int(x), Self::Int(y)) => Ok(x.cmp(&y)),
            (Self::Ratio(x), Self::Ratio(y)) => Ok(x.cmp(&y)),
            (Self::Real(x), Self::Real(y)) => {
                finite(x)?.partial_cmp(&finite(y)?).ok_or(Fault::Domain)
            }
            _ => Err(Fault::Domain),
        }
    }
    pub fn floor(self) -> Checked<Self> {
        Ok(Self::Int(match self {
            Self::Int(x) => x,
            Self::Ratio(x) => x.floor(),
            Self::Real(x) if (i64::MIN as f64..-(i64::MIN as f64)).contains(&x) => x.floor() as i64,
            _ => return Err(Fault::Domain),
        }))
    }
    pub fn negated(self) -> Checked<Self> {
        match self {
            Self::Real(x) => Ok(Self::Real(finite(-x)?)),
            Self::Complex(a, b) => Ok(Self::Complex(finite(-a)?, finite(-b)?)),
            _ => Self::small(self.domain(), 0).binary("-", self),
        }
    }
    pub fn conj(self) -> Checked<Self> {
        Ok(match self {
            Self::Complex(x, y) => Self::Complex(finite(x)?, finite(-y)?),
            Self::ExactComplex(x, y) => Self::ExactComplex(x, Q::from(0).checked_sub(y)?),
            _ => self,
        })
    }
    pub fn binary(self, op: &str, rhs: Self) -> Checked<Self> {
        use Number::{Complex, ExactComplex, Int, Ratio, Real};
        if op == "^"
            && let Int(n) = rhs
        {
            return self.pow_integer(n);
        }
        if matches!(op, "min" | "max") {
            let ord = self.compare(rhs)?;
            return Ok(
                if (op == "max" && ord.is_lt()) || (op == "min" && ord.is_gt()) {
                    rhs
                } else {
                    self
                },
            );
        }
        match (self, rhs) {
            (Int(a), Int(b)) if op == "/" => Ok(Ratio(exact(a.into(), b.into(), op)?)),
            (Int(a), Int(b)) => Ok(Int(match op {
                "+" => a.checked_add(b),
                "-" => a.checked_sub(b),
                "*" => a.checked_mul(b),
                _ => return Err(Fault::Domain),
            }
            .ok_or(ArithmeticError::Overflow)?)),
            (Ratio(a), Int(b)) if matches!(op, "*" | "/") => Ok(Ratio(exact(a, b.into(), op)?)),
            (Int(a), Ratio(b)) if matches!(op, "*" | "/") => Ok(Ratio(exact(a.into(), b, op)?)),
            (Ratio(a), Ratio(b)) => Ok(Ratio(exact(a, b, op)?)),
            (Real(a), Real(b)) => Ok(Real(ordered(a, b, op)?)),
            (Complex(a, b), Complex(c, d)) => {
                let (x, y) = complex(a, b, c, d, op, ordered)?;
                Ok(Complex(x, y))
            }
            (ExactComplex(a, b), ExactComplex(c, d)) => {
                let (x, y) = complex(a, b, c, d, op, exact)?;
                Ok(ExactComplex(x, y))
            }
            _ => Err(Fault::Domain),
        }
    }
    pub fn pow_integer(self, n: i64) -> Checked<Self> {
        let x = if n < 0 {
            Self::small(self.domain(), 1).binary("/", self)?
        } else {
            self
        };
        let k = n.unsigned_abs();
        if k == 0 {
            return Ok(Self::small(self.domain(), 1));
        }
        let mut product = x;
        for bit in (0..63 - k.leading_zeros()).rev() {
            product = product.binary("*", product)?;
            if (k >> bit) & 1 == 1 {
                product = product.binary("*", x)?
            }
        }
        Ok(product)
    }
}
impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Int(x) => write!(f, "{x}"),
            Self::Ratio(q) if q.denominator() == 1 => write!(f, "{}", q.numerator()),
            Self::Ratio(q) => write!(f, "{}/{}", q.numerator(), q.denominator()),
            Self::Real(x) => write!(f, "{x}"),
            Self::Complex(a, b) => write!(f, "({a}, {b})"),
            Self::ExactComplex(a, b) => write!(f, "({}, {})", Self::Ratio(a), Self::Ratio(b)),
        }
    }
}
