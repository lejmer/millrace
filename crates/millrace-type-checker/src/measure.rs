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
        (Type::Number(D::Rational, u), Type::Number(D::Int, v)) => u == v,
        (Type::Vector(t, a, r), Type::Vector(u, b, s)) => {
            r == s && compatible_axis(a, b) && assignable(t, u)
        }
        (Type::Matrix(t, a, b), Type::Matrix(u, c, d)) => {
            compatible_axis(a, c) && compatible_axis(b, d) && assignable(t, u)
        }
        _ => false,
    }
}
pub fn compatible_axis(a: &millrace_symbols::Axis, b: &millrace_symbols::Axis) -> bool {
    use millrace_symbols::Axis;
    a == b
        || matches!(
            (a, b),
            (Axis::Dynamic, Axis::Size(_)) | (Axis::Size(_), Axis::Dynamic)
        )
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
        "/" => (if d == D::Int { D::Rational } else { d }, u.product(v, -1)?),
        "^" if v.0.is_empty() && u.0.is_empty() => (d, Measure::default()),
        _ => return None,
    };
    Some(Type::Number(domain, units))
}
