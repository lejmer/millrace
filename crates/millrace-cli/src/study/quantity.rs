//! Exact rendering of storage values. No binary floating-point conversions.
use millrace::Cell;
use millrace_messages::{Label, Locale};
use millrace_symbols::{Measure, Type};

fn parts(value: Cell) -> Option<(i128, i128)> {
    match value {
        Cell::Bool(_) => None,
        Cell::Int(i) => Some((i.into(), 1)),
        Cell::Ratio(r) => Some((r.numerator().into(), r.denominator().into())),
    }
}

/// Prefer short terminating decimals. Preserve recurring or very long
/// fractions exactly, even for wide differences and compound measures.
fn decimal(n: i128, d: i128, scale: i64) -> String {
    let (mut a, mut b) = (n.unsigned_abs(), d as u128);

    while b != 0 {
        (a, b) = (b, a % b);
    }

    let n = n / a as i128;
    let d = d / a as i128;

    let sign = if n < 0 {
        "-"
    } else {
        ""
    };

    let fraction = || {
        if scale == 0 {
            format!("{n}/{d}")
        } else {
            format!("({n}/{d}) × 10^{}", -i128::from(scale))
        }
    };

    if scale.unsigned_abs() > 18 {
        return fraction();
    }

    let mut digits = (n.unsigned_abs() / d as u128).to_string();
    let mut remainder = n.unsigned_abs() % d as u128;
    let mut places = scale;

    for _ in 0..18 {
        if remainder == 0 {
            break;
        }

        let Some(next) = remainder.checked_mul(10) else {
            return fraction();
        };

        digits.push(char::from(b'0' + (next / d as u128) as u8));
        remainder = next % d as u128;
        places += 1;
    }

    if remainder != 0 {
        return fraction();
    }

    if places <= 0 {
        if n != 0 {
            digits.extend(std::iter::repeat_n('0', (-places) as usize));
        }
    } else {
        let at = places as usize;

        if digits.len() <= at {
            digits = format!("{digits:0>width$}", width = at + 1);
        }

        digits.insert(digits.len() - at, '.');
    }

    format!("{sign}{digits}")
}

fn unit(locale: Locale, measure: &Measure, one: bool) -> String {
    const SHARES: &str = "std.finance.Instrument";
    const LOTS: &str = "std.finance.LotCount";

    let mut factors = measure.0.iter();

    match (factors.next(), factors.next()) {
        (Some((basis, 1)), None) if &*basis.dimension == SHARES => {
            return locale.label(if one {
                Label::Share
            } else {
                Label::Shares
            });
        }
        (Some((basis, 1)), None) if &*basis.dimension == LOTS => {
            return locale.label(if one {
                Label::Lot
            } else {
                Label::Lots
            });
        }
        (Some((a, 1)), Some((b, -1))) | (Some((b, -1)), Some((a, 1)))
            if measure.0.len() == 2 && &*a.dimension == SHARES && &*b.dimension == LOTS =>
        {
            return locale.label(if one {
                Label::SinglePerLot
            } else {
                Label::PerLot
            });
        }
        _ => {}
    }

    let mut top = Vec::new();
    let mut bottom = Vec::new();

    for (basis, power) in &*measure.0 {
        let name = if basis.identity.contains('<') {
            &*basis.identity
        } else {
            basis.identity.rsplit('.').next().unwrap()
        };

        let part = if power.unsigned_abs() == 1 {
            name.to_string()
        } else {
            format!("{name}^{}", power.unsigned_abs())
        };

        if *power > 0 {
            top.push(part)
        } else {
            bottom.push(part)
        }
    }

    let numerator = top.join("·");

    if bottom.is_empty() {
        return numerator;
    }

    let denominator = if bottom.len() == 1 {
        bottom.remove(0)
    } else {
        format!("({})", bottom.join("·"))
    };

    format!(
        "{}/{denominator}",
        if numerator.is_empty() {
            "1"
        } else {
            &numerator
        }
    )
}

fn number(n: i128, d: i128, ty: Option<&Type>, locale: Locale) -> String {
    let Some(Type::Number(_, m)) = ty else {
        return decimal(n, d, 0);
    };

    let Some(scale) = m.scale() else {
        return format!("{} {}", decimal(n, d, 0), locale.label(Label::Storage));
    };

    let value = decimal(n, d, scale);

    if m.0.is_empty() {
        return value;
    }

    let suffix = unit(locale, m, n.unsigned_abs() == d as u128 && scale == 0);

    format!("{value} {suffix}")
}

pub fn display(value: Cell, ty: Option<&Type>, locale: Locale) -> String {
    if let Some((n, d)) = parts(value) {
        number(n, d, ty, locale)
    } else {
        crate::run::display(value)
    }
}

pub fn delta(left: Cell, right: Cell, ty: Option<&Type>, locale: Locale) -> String {
    if left == right {
        return "—".into();
    }

    let (Some((a, b)), Some((x, y))) = (parts(left), parts(right)) else {
        return format!("{} → {}", crate::run::display(left), crate::run::display(right));
    };

    let difference = x * b - a * y;

    let sign = if difference > 0 {
        "+"
    } else {
        ""
    };

    format!("{sign}{}", number(difference, b * y, ty, locale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_decimal_or_fraction() {
        assert_eq!(decimal(4800, 1, 2), "48.00");
        assert_eq!(decimal(-1, 2, 2), "-0.005");
        assert_eq!(decimal(1, 200, 0), "0.005");
        assert_eq!(decimal(1, 3, 0), "1/3");
        assert_eq!(decimal(42, 1, -2), "4200");
        assert_eq!(decimal(-100, 8, 2), "-0.125");
        assert_eq!(decimal(0, 7, 2), "0.00");

        assert_eq!(
            delta(Cell::Int(i64::MIN), Cell::Int(i64::MAX), None, Locale::default()),
            "+18446744073709551615"
        );
    }
}
