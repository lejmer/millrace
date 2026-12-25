//! Decode external values in storage units. JSON preserves array boundaries,
//! and exact numbers are read from their original decimal spelling.
use millrace::{Cell, Data};
use millrace_binder::parse_number;
use millrace_numerics::{Array, Fault, Number as N, Rational, Shape};
use millrace_symbols::{Domain as D, Type};
use serde_json::Value;

fn rational(s: &str) -> Option<Rational> {
    if let Some((a, b)) = s.split_once('/') {
        Rational::new(a.parse().ok()?, b.parse().ok()?).ok()
    } else {
        parse_number(s, 0)
    }
}
pub fn scalar(ty: &Type, s: &str) -> Option<Cell> {
    match ty {
        Type::Bool => Some(Cell::Bool(s.parse().ok()?)),
        Type::Number(D::Int, _) => Some(Cell::Int(s.parse().ok()?)),
        Type::Number(D::Rational, _) => Some(Cell::Ratio(rational(s)?)),
        _ => None,
    }
}
fn number(d: D, v: &Value) -> Option<N> {
    let exact = |v: &Value| match v {
        Value::Number(x) => rational(x.as_str()),
        Value::String(s) => rational(s),
        _ => None,
    };
    let real = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    let pair = || {
        let [a, b] = v.as_array()?.as_slice() else {
            return None;
        };
        Some((a, b))
    };
    Some(match d {
        D::Int => N::Int(v.as_i64()?),
        D::Rational => N::Ratio(exact(v)?),
        D::Real => N::Real(real(v)?),
        D::Complex => {
            let (a, b) = pair()?;
            N::Complex(real(a)?, real(b)?)
        }
        D::ExactComplex => {
            let (a, b) = pair()?;
            N::ExactComplex(exact(a)?, exact(b)?)
        }
    })
}
fn decode(ty: &Type, v: &Value) -> Option<Data> {
    let array = |shape, items: &[Value]| {
        let d = ty.domain()?;
        Array::from_fn(shape, d, |i, j| {
            let x = match shape {
                Shape::Matrix(..) => &items[i][j],
                Shape::Column(_) => &items[i],
                Shape::Row(_) => &items[j],
            };
            number(d, x).ok_or(Fault::Domain)
        })
        .ok()
        .map(Data::Array)
    };
    match ty {
        Type::Bool => Some(Data::Bool(v.as_bool()?)),
        Type::Number(d, _) => Some(Data::Num(number(*d, v)?)),
        Type::Sequence(t) => Some(Data::List(
            v.as_array()?
                .iter()
                .map(|x| decode(t, x))
                .collect::<Option<Vec<_>>>()?
                .into(),
        )),
        Type::Vector(_, axis, row) => {
            let items = v.as_array()?;
            if axis.size().is_some_and(|n| n != items.len()) {
                return None;
            }
            let shape = if *row {
                Shape::Row(items.len())
            } else {
                Shape::Column(items.len())
            };
            array(shape, items)
        }
        Type::Matrix(_, rows, cols) => {
            let items = v.as_array()?;
            let n = cols
                .size()
                .or_else(|| items.first()?.as_array().map(Vec::len))?;
            if rows.size().is_some_and(|m| m != items.len())
                || items
                    .iter()
                    .any(|r| r.as_array().is_none_or(|r| r.len() != n))
            {
                return None;
            }
            array(Shape::Matrix(items.len(), n), items)
        }
        _ => None,
    }
}
pub fn value(ty: &Type, s: &str) -> Option<Data> {
    decode(ty, &serde_json::from_str(s).ok()?)
}
