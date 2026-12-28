use millrace_expression_ir::routine::{Builtin as B, Data as V};
use millrace_numerics::{Array, Factor, Fault, Number as N, Product, Shape, Solution, SolveBudget};
use millrace_symbols::Domain as D;

type Result<T> = std::result::Result<T, Fault>;

pub(crate) fn number(v: &V) -> Result<N> {
    if let V::Num(n) = v {
        Ok(*n)
    } else {
        Err(Fault::Domain)
    }
}

fn array(v: &V) -> Result<&Array> {
    if let V::Array(a) = v {
        Ok(a)
    } else {
        Err(Fault::Domain)
    }
}

pub(crate) fn int(v: &V) -> Result<i64> {
    if let N::Int(n) = number(v)? {
        Ok(n)
    } else {
        Err(Fault::Domain)
    }
}

pub(crate) fn length(v: &V) -> Result<usize> {
    match v {
        V::List(l) => Ok(l.len()),
        V::Array(a) => match a.shape() {
            Shape::Row(n) | Shape::Column(n) => Ok(n),
            Shape::Matrix(..) => a.shape().count(),
        },
        _ => Err(Fault::Domain),
    }
}

pub(crate) fn item(v: &V, i: usize) -> Result<V> {
    match v {
        V::List(l) => l.get(i).cloned().ok_or(Fault::Index),
        V::Array(a) => match a.shape() {
            Shape::Row(_) => Ok(V::Num(a.get(0, i)?)),
            Shape::Column(_) => Ok(V::Num(a.get(i, 0)?)),
            Shape::Matrix(_, cols) if cols != 0 => Ok(V::Num(a.get(i / cols, i % cols)?)),
            _ => Err(Fault::Index),
        },
        _ => Err(Fault::Domain),
    }
}

pub(crate) fn equal(a: &V, b: &V) -> Result<bool> {
    Ok(match (a, b) {
        (V::Absent, V::Absent) => true,
        (V::Absent, _) | (_, V::Absent) => false,
        (V::Bool(a), V::Bool(b)) => a == b,
        (V::Variant(a), V::Variant(b)) => a.code == b.code,
        (V::Num(a), V::Num(b)) => a == b,
        (V::List(a), V::List(b)) | (V::Record(a), V::Record(b)) => {
            if a.len() != b.len() {
                return Ok(false);
            }

            for (x, y) in a.iter().zip(b.iter()) {
                if !equal(x, y)? {
                    return Ok(false);
                }
            }

            true
        }
        (V::Array(a), V::Array(b)) => a.equals(b)?,
        (V::Collection(a), V::Collection(b)) => {
            if a.map != b.map || a.entries.len() != b.entries.len() {
                return Ok(false);
            }

            for (x, y) in a.entries.iter().zip(b.entries.iter()) {
                if !equal(&x.key, &y.key)? {
                    return Ok(false);
                }

                match (&x.value, &y.value) {
                    (None, None) => {}
                    (Some(l), Some(r)) if equal(l, r)? => {}
                    _ => return Ok(false),
                }
            }

            true
        }
        _ => return Err(Fault::Domain),
    })
}

fn product(p: Product) -> V {
    match p {
        Product::Scalar(n) => V::Num(n),
        Product::Array(a) => V::Array(a),
    }
}

fn power(a: &Array, n: i64) -> Result<Array> {
    let Shape::Matrix(m, k) = a.shape() else {
        return Err(Fault::Shape);
    };

    if n < 0 || m != k {
        return Err(Fault::Domain);
    }

    if n == 0 {
        return Array::from_fn(a.shape(), a.domain(), |i, j| Ok(N::small(a.domain(), i64::from(i == j))));
    }

    if n == 1 {
        return Ok(a.clone());
    }

    let h = power(a, n / 2)?;

    let Product::Array(sq) = h.contract(&h)? else {
        return Err(Fault::Shape);
    };

    if n % 2 == 0 {
        Ok(sq)
    } else {
        let Product::Array(out) = sq.contract(a)? else {
            return Err(Fault::Shape);
        };

        Ok(out)
    }
}

pub(crate) fn apply(
    op: B,
    args: &[&V],
    domain: Option<D>,
    budget: SolveBudget,
    mut record: impl FnMut(Solution) -> Result<()>,
) -> Result<V> {
    let a = *args.first().ok_or(Fault::Domain)?;
    let d = || domain.ok_or(Fault::Domain);
    let b = || args.get(1).copied().ok_or(Fault::Domain);

    Ok(match op {
        B::Collect
        | B::Sort
        | B::Project
        | B::Last
        | B::AsOf
        | B::NextVersion
        | B::ExactRow
        | B::Advance
        | B::Current
        | B::Stamp => {
            return Err(Fault::Domain);
        }
        B::Window | B::KnownAt | B::Since => {
            let V::View(view) = a else {
                return Err(Fault::Domain);
            };

            let instant = |i: usize| match args.get(i).copied() {
                Some(V::Num(N::Ratio(q))) => Ok(*q),
                _ => Err(Fault::Domain),
            };

            let narrowed = if op == B::Since {
                view.since(instant(1)?)
            } else if op == B::Window {
                view.window(instant(1)?, instant(2)?).ok_or(Fault::Domain)?
            } else {
                view.known_at(instant(1)?)
            };

            V::View(narrowed.into())
        }
        B::Neg | B::Conj => {
            let f = |x: N| {
                if op == B::Conj {
                    x.conj()
                } else {
                    x.negated()
                }
            };

            if let V::Array(a) = a {
                V::Array(a.map(a.domain(), f)?)
            } else {
                V::Num(f(number(a)?)?)
            }
        }
        B::Not => {
            let V::Bool(a) = a else {
                return Err(Fault::Domain);
            };

            V::Bool(!a)
        }
        B::Floor => V::Num(number(a)?.floor()?),
        B::Grid(mode) => {
            V::Num(mode.project(number(a)?, number(b()?)?, args.get(2).copied().map(number).transpose()?)?)
        }
        B::ToReal => V::Num(number(a)?.to_real()?),
        B::Widen => V::Num(N::Ratio(int(a)?.into())),
        B::Cartesian => V::Num(match (number(a)?, number(b()?)?) {
            (N::Ratio(x), N::Ratio(y)) => N::ExactComplex(x, y),
            (N::Real(x), N::Real(y)) => N::Complex(x, y),
            _ => return Err(Fault::Domain),
        }),
        B::RealPart | B::ImagPart => V::Num(match number(a)? {
            N::ExactComplex(x, y) => N::Ratio(if op == B::RealPart {
                x
            } else {
                y
            }),
            N::Complex(x, y) => N::Real(if op == B::RealPart {
                x
            } else {
                y
            }),
            _ => return Err(Fault::Domain),
        }),
        B::Sqrt | B::Exp | B::Ln | B::Cos | B::Sin | B::Erfc => {
            let N::Real(x) = number(a)? else {
                return Err(Fault::Domain);
            };

            let y = match op {
                B::Exp => x.exp(),
                B::Ln => x.ln(),
                B::Cos => x.cos(),
                B::Sin => x.sin(),
                B::Erfc => millrace_numerics::erfc(x),
                _ => x.sqrt(),
            };

            if !y.is_finite() {
                return Err(Fault::Domain);
            }

            V::Num(N::Real(y))
        }
        B::Length => V::Num(N::Int(length(a)? as i64)),
        B::Rows | B::Cols => {
            let (m, n) = array(a)?.shape().extents();

            V::Num(N::Int(if op == B::Rows {
                m
            } else {
                n
            } as i64))
        }
        B::Index => {
            let k = |v: &V| usize::try_from(int(v)?).map_err(|_| Fault::Index);
            let i = k(b()?)?;

            if let Some(j) = args.get(2) {
                V::Num(array(a)?.get(i, k(j)?)?)
            } else {
                item(a, i)?
            }
        }
        B::Transpose => V::Array(array(a)?.transpose()),
        B::Adjoint => {
            let v = array(a)?;

            V::Array(v.map(v.domain(), N::conj)?.transpose())
        }
        B::Contract => product(array(a)?.contract(array(b()?)?)?),
        B::Dot => product(array(a)?.transpose().contract(array(b()?)?)?),
        B::Outer => product(array(a)?.contract(&array(b()?)?.transpose())?),
        B::MatrixPower => V::Array(power(array(a)?, int(b()?)?)?),
        B::Rank | B::Inverse | B::Solve => {
            let f = Factor::new(array(a)?, budget)?;

            if op == B::Rank {
                return Ok(V::Num(N::Int(f.rank as i64)));
            }

            let solution = if op == B::Inverse {
                f.inverse()?
            } else {
                f.solve(array(b()?)?)?
            };

            let value = solution.value.clone();

            record(solution)?;

            V::Array(value)
        }
        B::Eq | B::Ne => V::Bool(equal(a, b()?)? == (op == B::Eq)),
        B::Lt | B::Le | B::Gt | B::Ge => {
            let cmp = number(a)?.compare(number(b()?)?)?;

            V::Bool(match op {
                B::Lt => cmp.is_lt(),
                B::Le => cmp.is_le(),
                B::Gt => cmp.is_gt(),
                _ => cmp.is_ge(),
            })
        }
        _ => {
            let op = match op {
                B::Add => "+",
                B::Sub => "-",
                B::Mul => "*",
                B::Div => "/",
                B::Min => "min",
                B::Max => "max",
                B::Pow => "^",
                _ => return Err(Fault::Domain),
            };

            let scalar = |x: N, y: N| {
                let result = x.binary(op, y)?;

                if matches!(result, N::Int(_)) && domain == Some(D::Rational) {
                    let N::Int(n) = result else {
                        unreachable!()
                    };

                    Ok(N::Ratio(n.into()))
                } else {
                    Ok(result)
                }
            };

            match (a, b()?) {
                (V::Array(x), V::Array(y)) => V::Array(x.zip(y, d()?, op)?),
                (V::Array(x), V::Num(y)) => V::Array(x.map(d()?, |v| scalar(v, *y))?),
                (V::Num(x), V::Array(y)) => V::Array(y.map(d()?, |v| scalar(*x, v))?),
                (V::Num(x), V::Num(y)) => V::Num(scalar(*x, *y)?),
                _ => return Err(Fault::Domain),
            }
        }
    })
}

pub(crate) fn fourier(value: &V, work: &mut usize) -> Result<V> {
    let V::List(values) = value else {
        return Err(Fault::Domain);
    };

    let n = values.len();

    if n < 2 || !n.is_power_of_two() {
        return Err(Fault::Domain);
    }

    let cost = n.checked_mul(n.ilog2() as usize + 2).ok_or(Fault::Limit)?;

    *work = work.checked_sub(cost).ok_or(Fault::Limit)?;

    let mut buffer = Vec::with_capacity(n);

    for value in values.iter() {
        let N::Complex(x, y) = number(value)? else {
            return Err(Fault::Domain);
        };

        buffer.push((x, y));
    }

    millrace_numerics::statistics::fourier::fft(&mut buffer).map_err(|_| Fault::Accuracy)?;

    if buffer.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return Err(Fault::Domain);
    }

    Ok(V::List(buffer.into_iter().map(|(x, y)| V::Num(N::Complex(x, y))).collect()))
}
