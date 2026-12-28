use millrace_symbols::{Domain as D, Measure, Type};

pub fn common_domain(a: D, b: D) -> Option<D> {
    if a == b {
        Some(a)
    } else if matches!((a, b), (D::Int, D::Rational) | (D::Rational, D::Int)) {
        Some(D::Rational)
    } else {
        None
    }
}

pub fn assignable(to: &Type, from: &Type) -> bool {
    if to == from {
        return true;
    }

    match (to, from) {
        (Type::View(required), Type::View(actual)) => required.accepts(actual),
        (Type::Number(D::Rational, u), Type::Number(D::Int, v)) => u == v,
        (Type::Vector(t, a, r), Type::Vector(u, b, s)) => r == s && compatible_axis(a, b) && t == u,
        (Type::Matrix(t, a, b), Type::Matrix(u, c, d)) => compatible_axis(a, c) && compatible_axis(b, d) && t == u,
        _ => false,
    }
}

pub fn compatible_axis(a: &millrace_symbols::Axis, b: &millrace_symbols::Axis) -> bool {
    use millrace_symbols::Axis;

    a == b || matches!((a, b), (Axis::Dynamic, Axis::Size(_)) | (Axis::Size(_), Axis::Dynamic))
}

pub fn scalar_result(op: &str, a: &Type, b: &Type) -> Option<Type> {
    if *a == Type::Bool && a == b && matches!(op, "==" | "!=" | "&&" | "||") {
        return Some(Type::Bool);
    }

    let (Type::Number(x, u), Type::Number(y, v)) = (a, b) else {
        return None;
    };

    let d = common_domain(*x, *y)?;

    if x != y && !matches!(op, "*" | "/") {
        return None;
    }

    let ordered = !matches!(d, D::Complex | D::ExactComplex);

    let (domain, units) = match op {
        "==" | "!=" if u == v => return Some(Type::Bool),
        "<" | "<=" | ">" | ">=" if ordered && u == v => return Some(Type::Bool),
        "+" | "-" if u == v => (d, u.clone()),
        "max" | "min" if ordered && u == v => (d, u.clone()),
        "*" => (d, u.product(v, 1)?),
        "/" => (
            if d == D::Int {
                D::Rational
            } else {
                d
            },
            u.quotient(v, 1)?,
        ),
        "^" if v.0.is_empty() && u.0.is_empty() => (d, Measure::default()),
        _ => return None,
    };

    Some(Type::Number(domain, units))
}

/// Invert the single remaining formal unit factor. A free unit variable
/// may represent an entire product, including the dimensionless identity.
pub fn infer_measure(formal: &Measure, actual: &Measure, unknown: &millrace_symbols::Basis) -> Option<Measure> {
    let &power = formal.0.get(unknown)?;
    let mut known = formal.clone();

    std::sync::Arc::make_mut(&mut known.0).remove(unknown);

    let mut residual = actual.quotient(&known, 1)?;

    for v in std::sync::Arc::make_mut(&mut residual.0).values_mut() {
        *v = v.checked_div(power).ok()?;
    }

    Some(residual)
}

/// Q1 permits inferring a single unit only when cancellation leaves one
/// basis with the required exponent and dimension.
pub fn infer_unit(
    formal: &Measure,
    actual: &Measure,
    unknown: &millrace_symbols::Basis,
) -> Option<millrace_symbols::Basis> {
    let &power = formal.0.get(unknown)?;

    // Subtract only known factors. This avoids allocating a residual map
    // and never negates the unknown exponent, which can be i64::MIN.
    let mut candidate = None;

    for (basis, &expected) in formal.0.iter() {
        if basis == unknown {
            continue;
        }

        let found = actual.0.get(basis).copied().unwrap_or_else(|| 0.into());

        if found != expected {
            if candidate.is_some() || found.checked_sub(expected).ok()? != power {
                return None;
            }

            candidate = Some(basis);
        }
    }

    for (basis, &found) in actual.0.iter() {
        if !formal.0.contains_key(basis) {
            if candidate.is_some() || found != power {
                return None;
            }

            candidate = Some(basis);
        }
    }

    candidate.filter(|b| b.dimension == unknown.dimension).cloned()
}
