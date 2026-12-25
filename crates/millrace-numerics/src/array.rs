use crate::number::Checked;
use crate::{Fault, Number as N, Rational as Q};
use millrace_symbols::Domain as D;
use std::sync::Arc;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shape {
    Column(usize),
    Row(usize),
    Matrix(usize, usize),
}
impl Shape {
    pub fn extents(self) -> (usize, usize) {
        match self {
            Self::Column(m) => (m, 1),
            Self::Row(n) => (1, n),
            Self::Matrix(m, n) => (m, n),
        }
    }
    pub fn transposed(self) -> Self {
        match self {
            Self::Column(n) => Self::Row(n),
            Self::Row(n) => Self::Column(n),
            Self::Matrix(m, n) => Self::Matrix(n, m),
        }
    }
    pub fn count(self) -> Checked<usize> {
        let (r, c) = self.extents();
        if r > i64::MAX as usize || c > i64::MAX as usize {
            return Err(Fault::Shape);
        }
        r.checked_mul(c)
            .filter(|&n| n <= i64::MAX as usize)
            .ok_or(Fault::Shape)
    }
}
#[derive(Clone, Debug)]
enum Storage {
    Int(Arc<Vec<i64>>),
    Rational(Arc<Vec<Q>>),
    Real(Arc<Vec<f64>>),
    ExactComplex(Arc<Vec<(Q, Q)>>),
    Complex(Arc<Vec<(f64, f64)>>),
}
#[derive(Clone, Debug)]
pub struct Array {
    shape: Shape,
    data: Storage,
    strides: (usize, usize),
}
#[derive(Clone, Debug)]
pub enum Product {
    Scalar(N),
    Array(Array),
}
impl Array {
    pub fn shape(&self) -> Shape {
        self.shape
    }
    pub fn strides(&self) -> (usize, usize) {
        self.strides
    }
    pub fn domain(&self) -> D {
        match &self.data {
            Storage::Int(_) => D::Int,
            Storage::Rational(_) => D::Rational,
            Storage::Real(_) => D::Real,
            Storage::ExactComplex(_) => D::ExactComplex,
            Storage::Complex(_) => D::Complex,
        }
    }
    pub fn from_fn(
        shape: Shape,
        domain: D,
        mut f: impl FnMut(usize, usize) -> Checked<N>,
    ) -> Checked<Self> {
        let count = shape.count()?;
        let (_, n) = shape.extents();
        macro_rules! buffer {
            ($variant:ident,$pattern:pat=>$item:expr) => {{
                let mut v = Vec::new();
                v.try_reserve_exact(count).map_err(|_| Fault::Limit)?;
                for i in 0..count {
                    let r = i / n;
                    let c = i % n;
                    let x = match f(r, c).map_err(|e| at(e, r, c, None))? {
                        $pattern => $item,
                        _ => return Err(Fault::Domain),
                    };
                    v.push(x)
                }
                Storage::$variant(Arc::new(v))
            }};
        }
        let data = match domain {
            D::Int => buffer!(Int,N::Int(x)=>x),
            D::Rational => buffer!(Rational,N::Ratio(x)=>x),
            D::Real => buffer!(Real,N::Real(x)=>finite(x)?),
            D::ExactComplex => buffer!(ExactComplex,N::ExactComplex(x,y)=>(x,y)),
            D::Complex => buffer!(Complex,N::Complex(x,y)=>(finite(x)?,finite(y)?)),
        };
        Ok(Self {
            shape,
            data,
            strides: (n, 1),
        })
    }
    pub fn get(&self, i: usize, j: usize) -> Checked<N> {
        let (r, c) = self.shape.extents();
        if i >= r || j >= c {
            return Err(Fault::Index);
        }
        let k = i * self.strides.0 + j * self.strides.1;
        Ok(match &self.data {
            Storage::Int(x) => N::Int(x[k]),
            Storage::Rational(x) => N::Ratio(x[k]),
            Storage::Real(x) => N::Real(x[k]),
            Storage::ExactComplex(x) => N::ExactComplex(x[k].0, x[k].1),
            Storage::Complex(x) => N::Complex(x[k].0, x[k].1),
        })
    }
    pub fn transpose(&self) -> Self {
        Self {
            shape: self.shape.transposed(),
            data: self.data.clone(),
            strides: (self.strides.1, self.strides.0),
        }
    }
    pub fn map(&self, d: D, mut f: impl FnMut(N) -> Checked<N>) -> Checked<Self> {
        Self::from_fn(self.shape, d, |i, j| f(self.get(i, j)?))
    }
    pub fn zip(&self, b: &Self, d: D, op: &str) -> Checked<Self> {
        if self.shape != b.shape {
            return Err(Fault::Shape);
        }
        Self::from_fn(self.shape, d, |i, j| {
            self.get(i, j)?.binary(op, b.get(i, j)?)
        })
    }
    pub fn equals(&self, b: &Self) -> Checked<bool> {
        if self.shape != b.shape {
            return Err(Fault::Shape);
        }
        let (m, n) = self.shape.extents();
        if n == 0 {
            return Ok(true);
        }
        for i in 0..m {
            for j in 0..n {
                if self.get(i, j)? != b.get(i, j)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    pub fn contract(&self, b: &Self) -> Checked<Product> {
        use Shape::{Column, Matrix, Row};
        let (m, k) = self.shape.extents();
        let (l, n) = b.shape.extents();
        if k != l {
            return Err(Fault::Shape);
        }
        let shape = match (self.shape, b.shape) {
            (Matrix(..), Matrix(..)) | (Column(_), Row(_)) => Some(Matrix(m, n)),
            (Row(_), Matrix(..)) => Some(Row(n)),
            (Matrix(..), Column(_)) => Some(Column(m)),
            (Row(_), Column(_)) => None,
            _ => return Err(Fault::Shape),
        };
        let zero = N::small(self.domain(), 0).binary("*", N::small(b.domain(), 0))?;
        let dot = |i, j| {
            let mut acc = zero;
            for p in 0..k {
                let t = self
                    .get(i, p)?
                    .binary("*", b.get(p, j)?)
                    .map_err(|e| at(e, i, j, Some(p)))?;
                acc = if p == 0 {
                    t
                } else {
                    acc.binary("+", t).map_err(|e| at(e, i, j, Some(p)))?
                }
            }
            Ok(acc)
        };
        if let Some(s) = shape {
            Ok(Product::Array(Self::from_fn(s, zero.domain(), dot)?))
        } else {
            Ok(Product::Scalar(dot(0, 0)?))
        }
    }
}
fn finite(x: f64) -> Checked<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(Fault::Domain)
    }
}
fn at(e: Fault, row: usize, col: usize, k: Option<usize>) -> Fault {
    match e {
        Fault::Arithmetic(reason) => Fault::Component {
            row,
            col,
            k,
            reason,
        },
        _ => e,
    }
}
impl std::fmt::Display for Array {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (m, n) = self.shape.extents();
        write!(f, "[")?;
        for i in 0..m {
            if i != 0 {
                write!(f, ", ")?
            }
            let matrix = matches!(self.shape, Shape::Matrix(..));
            if matrix {
                write!(f, "[")?
            }
            for j in 0..n {
                if j != 0 {
                    write!(f, ", ")?
                }
                write!(f, "{}", self.get(i, j).unwrap())?
            }
            if matrix {
                write!(f, "]")?
            }
        }
        write!(f, "]")
    }
}
