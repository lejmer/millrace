//! Reference profile using exact rational arithmetic over stored components.
//! Complex coefficients use the real block representation [A -B; B A].
mod square;
use crate::number::Checked;
use crate::{Array, Fault, Number as N, Rational, Shape};
use millrace_symbols::Domain as D;
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive, Zero};

#[derive(Clone, Copy, Debug)]
pub struct SolveBudget {
    pub entries: usize,
    pub operations: usize,
    pub bits: u64,
}
impl Default for SolveBudget {
    fn default() -> Self {
        Self {
            entries: 1_048_576,
            operations: 16_777_216,
            bits: 16384,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Certificate {
    Algebraic,
    /// Squared singular cutoff and largest discarded squared singular value.
    Orthogonal {
        cutoff_squared: Q,
        discarded_squared: Q,
    },
    /// ||A||_F² ||A+||_F² e² < 1 proves all nonzero singular values retained.
    FullSpectrum {
        condition_bound_squared: Q,
        epsilon: Q,
    },
}
#[derive(Debug)]
pub struct Factor {
    pub rank: usize,
    pub certificate: Certificate,
    rows: usize,
    cols: usize,
    complex: bool,
    domain: D,
    original: Vec<Q>,
    factors: Factors,
    budget: SolveBudget,
}
#[derive(Debug)]
enum Factors {
    Square(square::Lu),
    Pseudoinverse(Vec<Q>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    PivotedLu,
    Greville,
    Orthogonal,
}
#[derive(Debug)]
pub struct Solution {
    pub method: Method,
    pub shape: (usize, usize),
    pub value: Array,
    pub rank: usize,
    pub warning: bool,
    pub residual_squared: Vec<Q>,
    pub certificate: Certificate,
}
fn big(q: Rational) -> Q {
    Q::new(q.numerator().into(), q.denominator().into())
}
fn exact(v: N) -> (Q, Q) {
    match v {
        N::Int(i) => (Q::from_integer(i.into()), Q::zero()),
        N::Ratio(q) => (big(q), Q::zero()),
        N::Real(x) => (Q::from_float(x).unwrap(), Q::zero()),
        N::ExactComplex(x, y) => (big(x), big(y)),
        N::Complex(x, y) => (Q::from_float(x).unwrap(), Q::from_float(y).unwrap()),
    }
}
fn narrow(q: &Q) -> Option<Rational> {
    Rational::new(q.numer().to_i64()?, q.denom().to_i64()?).ok()
}
fn rounded(q: &Q) -> Option<f64> {
    q.to_f64().filter(|x| x.is_finite())
}
fn convert(x: &Q, y: &Q, d: D) -> Option<N> {
    Some(match d {
        D::Int | D::Rational => N::Ratio(narrow(x)?),
        D::Real => N::Real(rounded(x)?),
        D::Complex => N::Complex(rounded(x)?, rounded(y)?),
        D::ExactComplex => N::ExactComplex(narrow(x)?, narrow(y)?),
    })
}
fn norm(v: &[Q]) -> Q {
    v.iter().map(|x| x * x).sum()
}
fn dot(v: &[Q], w: &[Q]) -> Q {
    v.iter()
        .zip(w)
        .filter(|(x, y)| !x.is_zero() && !y.is_zero())
        .map(|(x, y)| x * y)
        .sum()
}
fn limit(q: &Q, b: SolveBudget) -> Checked<()> {
    if q.numer().bits().max(q.denom().bits()) > b.bits {
        Err(Fault::Limit)
    } else {
        Ok(())
    }
}
fn budget(m: usize, n: usize, p: usize, b: SolveBudget) -> Checked<()> {
    let entries = m.checked_mul(n).ok_or(Fault::Limit)?;
    if entries > b.entries
        || m.max(n) > b.entries
        || entries.checked_mul(p).is_none_or(|v| v > b.operations)
    {
        return Err(Fault::Limit);
    }
    Ok(())
}
impl Factor {
    pub fn new(a: &Array, b: SolveBudget) -> Checked<Self> {
        let Shape::Matrix(rows, cols) = a.shape() else {
            return Err(Fault::Shape);
        };
        let domain = a.domain();
        let complex = matches!(domain, D::Complex | D::ExactComplex);
        let approximate = matches!(domain, D::Complex | D::Real);
        let blocks = 1 + usize::from(complex);
        let (m, n) = (
            rows.checked_mul(blocks).ok_or(Fault::Limit)?,
            cols.checked_mul(blocks).ok_or(Fault::Limit)?,
        );
        budget(m, n, n, b)?;
        let mut original = vec![Q::zero(); m * n];
        for j in 0..cols {
            for i in 0..rows {
                let (x, y) = exact(a.get(i, j)?);
                original[j * m + i] = x.clone();
                if complex {
                    original[j * m + rows + i] = y.clone();
                    original[(j + cols) * m + i] = -y;
                    original[(j + cols) * m + rows + i] = x
                }
            }
        }
        let mut rank = 0;

        let mut certificate = Certificate::Algebraic;
        let eps = Q::new(rows.max(cols).max(1).into(), (1u64 << 52).into());
        if approximate && eps >= Q::one() {
            return Err(Fault::Accuracy);
        }
        let orthogonal = approximate
            && (m == 0
                || (0..n).all(|j| {
                    (0..j).all(|k| {
                        dot(&original[j * m..(j + 1) * m], &original[k * m..(k + 1) * m]).is_zero()
                    })
                }));
        if !orthogonal
            && m == n
            && let Some(f) = square::Lu::factor(&original, n, b)?
        {
            let bound = if approximate {
                norm(&original) * f.bound(b)?
            } else {
                Q::zero()
            };
            if &bound * &eps * &eps < Q::one() {
                if approximate {
                    certificate = Certificate::FullSpectrum {
                        condition_bound_squared: bound,
                        epsilon: eps,
                    };
                }
                return Ok(Self {
                    rank: cols,
                    certificate,
                    rows,
                    cols,
                    complex,
                    domain,
                    original,
                    factors: Factors::Square(f),
                    budget: b,
                });
            }
        }
        let mut inverse = vec![Q::zero(); m * n];
        if orthogonal {
            let lengths: Vec<_> = (0..n)
                .map(|j| norm(&original[j * m..(j + 1) * m]))
                .collect();
            let cutoff = lengths.iter().max().cloned().unwrap_or_default() * &eps * &eps;
            let mut discarded = Q::zero();
            for (j, len) in lengths.into_iter().enumerate() {
                if len <= cutoff {
                    discarded = discarded.max(len);
                    continue;
                }
                rank += 1;
                for i in j * m..(j + 1) * m {
                    inverse[i] = &original[i] / &len;
                    limit(&inverse[i], b)?
                }
            }
            certificate = Certificate::Orthogonal {
                cutoff_squared: cutoff,
                discarded_squared: discarded,
            };
        } else {
            // Greville's column update. Reuse scratch for the projected column and row.
            let mut d = vec![Q::zero(); n];
            let mut row = vec![Q::zero(); m];
            for j in 0..n {
                let col = &original[j * m..(j + 1) * m];
                for k in 0..j {
                    d[k] = dot(&inverse[k * m..(k + 1) * m], col)
                }
                for i in 0..m {
                    row[i] = &col[i] - (0..j).map(|k| &original[k * m + i] * &d[k]).sum::<Q>()
                }
                let mut denominator = norm(&row);
                if denominator.is_zero() {
                    denominator = Q::one() + norm(&d[..j]);
                    for i in 0..m {
                        row[i] = (0..j).map(|k| &inverse[k * m + i] * &d[k]).sum()
                    }
                } else {
                    rank += 1
                }
                for i in 0..m {
                    row[i] /= &denominator;
                    limit(&row[i], b)?;
                    for k in 0..j {
                        inverse[k * m + i] -= &d[k] * &row[i];
                        limit(&inverse[k * m + i], b)?;
                    }
                    inverse[j * m + i] = row[i].clone();
                }
            }
            if approximate {
                let bound = norm(&original) * norm(&inverse);
                if &bound * &eps * &eps >= Q::one() {
                    return Err(Fault::Accuracy);
                }
                certificate = Certificate::FullSpectrum {
                    condition_bound_squared: bound,
                    epsilon: eps,
                };
            }
        }
        if rank % blocks != 0 {
            return Err(Fault::Accuracy);
        }
        Ok(Self {
            rank: rank / blocks,
            certificate,
            rows,
            cols,
            complex,
            domain,
            original,
            factors: Factors::Pseudoinverse(inverse),
            budget: b,
        })
    }
    pub fn inverse(&self) -> Checked<Solution> {
        if self.rows != self.cols {
            return Err(Fault::Shape);
        }
        if self.rank != self.rows {
            return Err(Fault::Rank);
        }
        let eye = Array::from_fn(Shape::Matrix(self.rows, self.rows), self.domain, |i, j| {
            Ok(N::small(self.domain, i64::from(i == j)))
        })?;
        self.solve(&eye)
    }
    pub fn solve(&self, rhs: &Array) -> Checked<Solution> {
        let (rows, p) = rhs.shape().extents();
        if rows != self.rows || matches!(rhs.shape(), Shape::Row(_)) {
            return Err(Fault::Shape);
        }
        if self.domain != rhs.domain()
            && !matches!(
                (self.domain, rhs.domain()),
                (D::Int, D::Rational) | (D::Rational, D::Int)
            )
        {
            return Err(Fault::Domain);
        }
        let blocks = 1 + usize::from(self.complex);
        let (m, n) = (self.rows * blocks, self.cols * blocks);
        budget(m, n, p, self.budget)?;
        budget(n, p, 1, self.budget)?;
        let shape = if matches!(rhs.shape(), Shape::Column(_)) {
            Shape::Column(self.cols)
        } else {
            Shape::Matrix(self.cols, p)
        };
        let mut b = vec![Q::zero(); m];
        let mut y = vec![Q::zero(); n];
        let mut output = Vec::with_capacity(self.cols * p);
        let mut residual_squared = Vec::with_capacity(p);
        for col in 0..p {
            for i in 0..rows {
                let (x, z) = exact(rhs.get(i, col)?);
                b[i] = x;
                if self.complex {
                    b[rows + i] = z
                }
            }
            match &self.factors {
                Factors::Square(f) => f.solve(&b, &mut y, self.budget)?,
                Factors::Pseudoinverse(inverse) => {
                    for (j, t) in y.iter_mut().enumerate() {
                        *t = dot(&inverse[j * m..(j + 1) * m], &b);
                        limit(t, self.budget)?
                    }
                }
            }
            for i in 0..self.cols {
                let imag = if self.complex {
                    &y[i + self.cols]
                } else {
                    &Q::zero()
                };
                let value = convert(&y[i], imag, self.domain).ok_or(Fault::Column(col))?;
                let (x, z) = exact(value);
                y[i] = x;
                if self.complex {
                    y[self.cols + i] = z
                }
                output.push(value)
            }
            let residual = (0..m)
                .map(|i| {
                    let error = (0..n)
                        .filter(|j| !self.original[j * m + i].is_zero())
                        .map(|j| &self.original[j * m + i] * &y[j])
                        .sum::<Q>()
                        - &b[i];
                    &error * &error
                })
                .sum();
            residual_squared.push(residual)
        }
        let domain = if self.domain == D::Int {
            D::Rational
        } else {
            self.domain
        };
        let value = Array::from_fn(shape, domain, |i, j| Ok(output[j * self.cols + i]))?;
        Ok(Solution {
            shape: (self.rows, self.cols),
            method: match &self.factors {
                Factors::Square(_) => Method::PivotedLu,
                _ if matches!(self.certificate, Certificate::Orthogonal { .. }) => {
                    Method::Orthogonal
                }
                _ => Method::Greville,
            },
            value,
            rank: self.rank,
            warning: p != 0 && self.rank < self.rows.min(self.cols),
            residual_squared,
            certificate: self.certificate.clone(),
        })
    }
}
