use crate::{compatible_axis as aligned, scalar_result};
use millrace_expression_ir::routine::Builtin as B;
use millrace_symbols::{Domain as D, Type as T, UnitPower};

fn transpose(a: &T) -> Option<T> {
    Some(match a {
        T::Vector(t, n, r) => T::Vector(t.clone(), n.clone(), !*r),
        T::Matrix(t, m, n) => T::Matrix(t.clone(), n.clone(), m.clone()),
        _ => return None,
    })
}

fn product(t: &T, u: &T) -> Option<T> {
    if let T::Pattern(ts) = t {
        let first = scalar_result("*", ts.first()?, u.element(0)?)?;

        for (i, x) in ts.iter().enumerate() {
            if scalar_result("*", x, u.element(i)?)? != first {
                return None;
            }
        }

        Some(first)
    } else if matches!(u, T::Pattern(_)) {
        product(u, t)
    } else {
        scalar_result("*", t, u)
    }
}

fn contract(a: &T, b: &T) -> Option<T> {
    Some(match (a, b) {
        (T::Matrix(t, m, k), T::Matrix(u, l, n)) if aligned(k, l) => {
            T::Matrix(product(t, u)?.into(), m.clone(), n.clone())
        }
        (T::Matrix(t, m, k), T::Vector(u, l, false)) if aligned(k, l) => {
            T::Vector(product(t, u)?.into(), m.clone(), false)
        }
        (T::Vector(t, k, true), T::Matrix(u, l, n)) if aligned(k, l) => {
            T::Vector(product(t, u)?.into(), n.clone(), true)
        }
        (T::Vector(t, k, true), T::Vector(u, l, false)) if aligned(k, l) => product(t, u)?,
        (T::Vector(t, m, false), T::Vector(u, n, true))
            if !matches!(&**t, T::Pattern(_)) && !matches!(&**u, T::Pattern(_)) =>
        {
            T::Matrix(product(t, u)?.into(), m.clone(), n.clone())
        }
        _ => return None,
    })
}

fn element(op: B, a: &T, b: &T, power: Option<i64>) -> Option<T> {
    let equality = matches!(op, B::Eq | B::Ne);

    let wrap = |t: T| {
        if equality {
            T::Bool
        } else {
            t
        }
    };

    let scalar = matches!(op, B::Mul | B::Div | B::Pow);

    match (a, b) {
        (T::Vector(t, m, r), T::Vector(u, n, s)) if r == s && aligned(m, n) => {
            return Some(wrap(T::Vector(element(op, t, u, None)?.into(), m.clone(), *r)));
        }
        (T::Matrix(t, m, n), T::Matrix(u, i, j)) if aligned(m, i) && aligned(n, j) => {
            return Some(wrap(T::Matrix(element(op, t, u, None)?.into(), m.clone(), n.clone())));
        }
        (T::Vector(t, m, r), T::Number(..)) if scalar => {
            return Some(T::Vector(element(op, t, b, power)?.into(), m.clone(), *r));
        }
        (T::Matrix(t, m, n), T::Number(..)) if scalar => {
            return Some(T::Matrix(element(op, t, b, power)?.into(), m.clone(), n.clone()));
        }
        (T::Number(..), T::Vector(..) | T::Matrix(..)) if op == B::Mul => {
            return element(op, b, a, None);
        }
        (T::Pattern(ts), _) | (_, T::Pattern(ts)) => {
            let mut values = vec![];

            for i in 0..ts.len() {
                values.push(element(op, a.element(i)?, b.element(i)?, power)?)
            }

            return Some(wrap(T::Pattern(values.into())));
        }
        (T::Number(d, u), T::Number(D::Int, v)) if op == B::Pow && v.0.is_empty() => {
            let domain = if *d == D::Int && power.is_none_or(|p| p < 0) {
                D::Rational
            } else {
                *d
            };

            let units = if u.0.is_empty() {
                u.clone()
            } else {
                u.raised(power?.into())?
            };

            return Some(T::Number(domain, units));
        }
        (T::Number(D::Real, _), T::Number(D::Real, _)) if op == B::Pow => {
            return scalar_result("^", a, b);
        }
        (T::Enum(_) | T::Nominal(..) | T::Sequence(_), _) if equality && a == b => return Some(T::Bool),
        _ => {}
    }

    scalar_result(
        match op {
            B::Add => "+",
            B::Sub => "-",
            B::Mul => "*",
            B::Div => "/",
            B::Eq => "==",
            B::Ne => "!=",
            B::Lt => "<",
            B::Gt => ">",
            B::Le => "<=",
            B::Ge => ">=",
            B::Max => "max",
            B::Min => "min",
            _ => return None,
        },
        a,
        b,
    )
}

pub fn result_type(op: B, args: &[&T], constant: Option<i64>) -> Option<T> {
    let int = T::number(D::Int);
    let a = *args.first()?;

    if matches!(op, B::Collect | B::Sort) {
        let (_, item) = millrace_symbols::known::iteration(a)?;

        if args.len() != 1 || (op == B::Sort && !matches!(item, T::Number(D::Int | D::Rational | D::Real, _))) {
            return None;
        }

        return Some(T::Sequence(item.clone().into()));
    }

    if let B::Collection(op) = op {
        use millrace_expression_ir::routine::CollectionOp as C;

        let c = millrace_symbols::known::collection(a)?;

        return match (op, args) {
            (C::Count, [_]) => Some(int),
            (C::Probe, [_, T::Sequence(item)]) if item.as_ref() == c.key => Some(T::Sequence(T::Bool.into())),
            (C::KeyAt, [_, i]) if **i == int => Some(c.key.clone()),
            (C::ValueAt, [_, i]) if **i == int => c.value.cloned(),
            (C::Contains, [_, k]) if *k == c.key => Some(T::Bool),
            (C::Remove, [_, k]) if *k == c.key => Some(a.clone()),
            (C::Include, [_, k]) if *k == c.key && c.value.is_none() => Some(a.clone()),
            (C::Put, [_, k, v]) if *k == c.key && Some(*v) == c.value => Some(a.clone()),
            (C::Get, [_, k]) if *k == c.key => Some(match c.value? {
                t @ T::Nullable(_) => t.clone(),
                t => T::Nullable(t.clone().into()),
            }),
            _ => None,
        };
    }

    if let T::View(schema) = a {
        if args.len() != op.arity() {
            return None;
        }

        let instant = |t: &&T| millrace_symbols::known::instant(t);

        return match op {
            B::ExactRow if instant(&args[1]) && *args[2] == int => Some(T::Nullable(a.clone().into())),
            B::Advance | B::NextVersion => Some(T::Nullable(a.clone().into())),
            B::Stamp => Some(T::Nominal(millrace_symbols::known::names::STAMP.into(), Default::default())),
            B::Current => Some(schema.payload.clone()),
            B::Project => {
                let T::Callable(params, out) = args[1] else {
                    return None;
                };

                if !matches!(params.as_ref(), [(_, t, true)] if *t==schema.payload)
                    || matches!(&**out, T::View(_) | T::Schema(_) | T::Nullable(_) | T::Callable(..))
                {
                    return None;
                }

                Some(T::View(millrace_symbols::Schema::structural((**out).clone()).into()))
            }
            B::Last | B::AsOf if args[1..].iter().all(instant) && !matches!(schema.payload, T::Nullable(_)) => {
                Some(T::Nullable(schema.payload.clone().into()))
            }
            B::Window | B::KnownAt | B::Since if args[1..].iter().all(instant) => Some(a.clone()),
            _ => None,
        };
    }

    if let B::Grid(_) = op {
        if !(2..=3).contains(&args.len()) {
            return None;
        }

        let step = args[1];

        let T::Number(D::Int | D::Rational | D::Real, unit) = step else {
            return None;
        };

        let result = match a {
            T::Point(p) if &p.displacement == step => a,
            T::Number(D::Int | D::Rational | D::Real, u) if u == unit => step,
            _ => return None,
        };

        return args.get(2).is_none_or(|t| *t == result).then(|| result.clone());
    }

    if args.len() != op.arity() && !(op == B::Index && args.len() == 3) {
        return None;
    }

    if let [left, right] = args
        && (matches!(left, T::Point(_)) || matches!(right, T::Point(_)))
    {
        return match (op, *left, *right) {
            (B::Sub, T::Point(p), T::Point(q)) if p == q => Some(p.displacement.clone()),
            (B::Add | B::Sub, T::Point(p), d) if &p.displacement == d => Some((*left).clone()),
            (B::Add, d, T::Point(p)) if &p.displacement == d => Some((*right).clone()),
            (B::Eq | B::Ne, T::Point(p), T::Point(q)) if p == q => Some(T::Bool),
            (B::Lt | B::Gt | B::Le | B::Ge, T::Point(p), T::Point(q))
                if p == q && matches!(p.displacement, T::Number(..)) =>
            {
                Some(T::Bool)
            }
            _ => None,
        };
    }

    Some(match op {
        B::Neg | B::Conj if a.domain().is_some() => a.clone(),
        B::Not if *a == T::Bool => T::Bool,
        B::Transpose | B::Adjoint => transpose(a)?,
        B::Dot => {
            if !matches!((a, args[1]), (T::Vector(_, _, false), T::Vector(_, _, false))) {
                return None;
            }

            contract(&transpose(a)?, args[1])?
        }
        B::Outer => contract(a, &transpose(args[1])?)?,
        B::Contract => contract(a, args[1])?,
        B::Index => {
            if args[1..].iter().any(|i| **i != int) {
                return None;
            }

            match a {
                T::Vector(t, ..) | T::Sequence(t) if args.len() == 2 => {
                    if matches!(&**t, T::Pattern(_)) {
                        t.element(constant?.try_into().ok()?)?.clone()
                    } else {
                        (**t).clone()
                    }
                }
                T::Matrix(t, ..) if args.len() == 3 => (**t).clone(),
                _ => return None,
            }
        }
        B::Length if matches!(a, T::Vector(..) | T::Sequence(_)) => int,
        B::Rows | B::Cols | B::Rank if matches!(a, T::Matrix(..)) => int,
        B::Solve | B::Inverse => {
            let T::Matrix(t, m, n) = a else {
                return None;
            };

            if op == B::Inverse {
                if !aligned(m, n) {
                    return None;
                }

                let v = scalar_result("/", &T::number(t.domain()?), t)?;

                T::Matrix(v.into(), n.clone(), m.clone())
            } else {
                match args[1] {
                    T::Vector(u, k, false) if aligned(k, m) => {
                        T::Vector(scalar_result("/", u, t)?.into(), n.clone(), false)
                    }
                    T::Matrix(u, k, p) if aligned(k, m) => {
                        T::Matrix(scalar_result("/", u, t)?.into(), n.clone(), p.clone())
                    }
                    _ => return None,
                }
            }
        }
        B::MatrixPower
            if *args[1] == int
                && matches!(
                    a,
                    T::Matrix(t, m, n)
                        if aligned(m, n) && matches!(&**t, T::Number(_, u) if u.0.is_empty())
                ) =>
        {
            a.clone()
        }
        B::Fourier if *a == T::Sequence(T::number(D::Complex).into()) => a.clone(),
        B::Floor | B::ToReal | B::Widen | B::Sqrt | B::Exp | B::Ln | B::Cos | B::Sin | B::Erfc => {
            let T::Number(d, u) = a else {
                return None;
            };

            match op {
                B::Floor if matches!(d, D::Int | D::Rational | D::Real) => T::Number(D::Int, u.clone()),
                B::ToReal if matches!(d, D::Int | D::Rational) => T::Number(D::Real, u.clone()),
                B::Widen if *d == D::Int => T::Number(D::Rational, u.clone()),
                B::Exp | B::Ln | B::Cos | B::Sin | B::Erfc if *d == D::Real && u.0.is_empty() => a.clone(),
                B::Sqrt if *d == D::Real => T::Number(D::Real, u.raised(UnitPower::HALF)?),
                _ => return None,
            }
        }
        B::Cartesian if a == args[1] => match a {
            T::Number(D::Rational, u) => T::Number(D::ExactComplex, u.clone()),
            T::Number(D::Real, u) => T::Number(D::Complex, u.clone()),
            _ => return None,
        },
        B::RealPart | B::ImagPart => match a {
            T::Number(D::ExactComplex, u) => T::Number(D::Rational, u.clone()),
            T::Number(D::Complex, u) => T::Number(D::Real, u.clone()),
            _ => return None,
        },
        B::Add
        | B::Sub
        | B::Mul
        | B::Div
        | B::Pow
        | B::Eq
        | B::Ne
        | B::Min
        | B::Max
        | B::Lt
        | B::Gt
        | B::Le
        | B::Ge => {
            if matches!(op, B::Min | B::Max | B::Lt | B::Le | B::Gt | B::Ge) && !matches!(a, T::Number(..)) {
                return None;
            }

            element(op, a, args[1], constant)?
        }
        _ => return None,
    })
}

/// Integer facts needed for result units, domains and patterned indexing.
pub fn known_int(op: B, a: i64, fixed: Option<i64>) -> Option<i64> {
    match (op, fixed) {
        (B::Neg, _) => a.checked_neg(),
        (B::Add, Some(b)) => a.checked_add(b),
        (B::Sub, Some(b)) => a.checked_sub(b),
        (B::Mul, Some(b)) => a.checked_mul(b),
        (B::Pow, Some(b)) => u32::try_from(b).ok().and_then(|k| a.checked_pow(k)),
        _ => None,
    }
}
