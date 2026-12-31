//! Final decisions over exact aggregates. Never round a large integer
//! contrast to binary64 before comparing it with the requested limit.
use num_rational::BigRational as Q;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agreement {
    Within,
    Outside,
    Unresolved,
}

pub enum Reference {
    Mean {
        count: u64,
        scale: u8,
    },
    Percent {
        total: i128,
    },
}

/// The absolute error bound and tolerance are in the same units as the
/// statistic (percentage points for a relative comparison). Sampling
/// standard errors do not establish deterministic error bounds.
pub fn compare(total: i128, reference: Reference, error: f64, tolerance: f64) -> Agreement {
    let (Some(error), Some(limit)) = (Q::from_float(error), Q::from_float(tolerance)) else {
        return Agreement::Unresolved;
    };

    if error < Q::from_integer(0.into()) || limit < Q::from_integer(0.into()) {
        return Agreement::Unresolved;
    }

    let delta = Q::from_integer(total.unsigned_abs().into());

    let magnitude = match reference {
        Reference::Mean { count: 0, .. } | Reference::Percent { total: 0 } => return Agreement::Unresolved,
        Reference::Mean { count, scale } => {
            delta / Q::from_integer(count.into()) / Q::from_integer(10.into()).pow(i32::from(scale))
        }
        Reference::Percent { total } => delta * Q::new(100.into(), total.unsigned_abs().into()),
    };

    if &magnitude + &error <= limit {
        Agreement::Within
    } else if magnitude - error > limit {
        Agreement::Outside
    } else {
        Agreement::Unresolved
    }
}

#[test]
fn uncertainty_straddles_limit_and_one_unit_survives_conversion() {
    let mean = Reference::Mean { count: 2, scale: 0 };

    assert_eq!(compare(20, mean, 0.1, 10.), Agreement::Unresolved);
    assert_eq!(compare(1, Reference::Percent { total: 0 }, 0., 1.), Agreement::Unresolved);

    let large = 1_i128 << 70;

    assert_eq!(
        compare(large + 1, Reference::Mean { count: 1, scale: 0 }, 0., large as f64),
        Agreement::Outside
    );

    assert_eq!(compare(99, Reference::Mean { count: 1, scale: 0 }, 1., 100.), Agreement::Within);
}
