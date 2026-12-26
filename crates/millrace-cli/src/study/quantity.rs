pub(super) use crate::presentation::quantity::display;
use crate::presentation::quantity::{number, parts};
use millrace::Cell;
use millrace_messages::Locale;
use millrace_symbols::Type;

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
    use crate::presentation::quantity::decimal;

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
