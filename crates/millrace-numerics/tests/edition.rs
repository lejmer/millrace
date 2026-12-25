use millrace_numerics::{
    Array, Factor, Fault, Number as N, Product, Rational as Q, Shape as S, SolveBudget,
};
use millrace_symbols::Domain as D;
fn int(shape: S, data: &[i64]) -> Array {
    let (_, n) = shape.extents();
    Array::from_fn(shape, D::Int, |i, j| Ok(N::Int(data[i * n + j]))).unwrap()
}
#[test]
fn scalar_rules() {
    assert_eq!(
        N::Int(2).pow_integer(-3),
        Ok(N::Ratio(Q::new(1, 8).unwrap()))
    );
    assert_eq!(N::Int(1).pow_integer(i64::MIN), Ok(N::Ratio(1.into())));
    assert_eq!(N::Int(0).pow_integer(0), Ok(N::Int(1)));
    assert!(N::Int(2).pow_integer(63).is_err());
    assert!(N::Real(0.).binary("/", N::Real(-0.)).is_err());
    assert!(
        N::Complex(f64::MAX, 0.)
            .binary("*", N::Complex(2., 0.))
            .is_err()
    );
    assert!(N::Complex(1., 0.).compare(N::Complex(2., 0.)).is_err());
    let z = N::ExactComplex(3.into(), 4.into());
    assert_eq!(z.binary("/", z), Ok(N::ExactComplex(1.into(), 0.into())));
}
#[test]
fn views() {
    let a = int(S::Matrix(2, 3), &[1, 2, 3, 4, 5, 6]);
    let b = a.transpose();
    assert_eq!(b.strides(), (1, 3));
    assert!(b.transpose().equals(&a).unwrap());
    let Product::Array(s) = a.contract(&b).unwrap() else {
        panic!()
    };
    assert_eq!(s.to_string(), "[[14, 32], [32, 77]]");
    assert!(a.zip(&b, D::Int, "+").is_err());
    assert!(a.contract(&a).is_err());
    assert!(a.get(2, 1).is_err());
    let x = int(S::Column(3), &[i64::MAX, 1, -1]);
    assert!(matches!(
        x.transpose().contract(&int(S::Column(3), &[1, 1, 1])),
        Err(Fault::Component { k: Some(1), .. })
    ));
}
#[test]
fn certificates() {
    for (m, n, a, b, p, rank, expected) in [
        (2, 2, &[2, 0, 0, 3][..], &[4, 9][..], 1, 2, "[[2], [3]]"),
        (2, 2, &[1, 1, 2, 2], &[2, 4], 1, 1, "[[1], [1]]"),
        (2, 2, &[1, 1, 2, 2], &[1, 3], 1, 1, "[[7/10], [7/10]]"),
        (3, 1, &[1, 2, 3], &[2, 4, 6], 1, 1, "[[2]]"),
        (3, 1, &[1, 1, 1], &[1, 2, 6], 1, 1, "[[3]]"),
        (
            3,
            2,
            &[1, 2, 2, 4, 0, 0],
            &[1, 2, 5],
            1,
            1,
            "[[1/5], [2/5]]",
        ),
        (2, 3, &[1, 1, 0, 0, 0, 1], &[4, 3], 1, 2, "[[2], [2], [3]]"),
        (
            2,
            3,
            &[1, 1, 0, 2, 2, 0],
            &[1, 3],
            1,
            1,
            "[[7/10], [7/10], [0]]",
        ),
        (2, 2, &[0, 0, 0, 0], &[3, 4], 1, 0, "[[0], [0]]"),
        (
            2,
            2,
            &[1, 1, 2, 2],
            &[2, 1, 4, 3],
            2,
            1,
            "[[1, 7/10], [1, 7/10]]",
        ),
        (0, 3, &[], &[], 1, 0, "[[0], [0], [0]]"),
        (2, 0, &[], &[1, 2, 3, 4], 2, 0, "[]"),
    ] {
        let f = Factor::new(&int(S::Matrix(m, n), a), SolveBudget::default()).unwrap();
        let s = f.solve(&int(S::Matrix(m, p), b)).unwrap();
        assert_eq!(s.value.to_string(), expected);
        assert_eq!(s.value.shape(), S::Matrix(n, p));
        assert_eq!(s.rank, rank);
        assert_eq!(s.warning, rank < m.min(n));
        if m == n {
            assert_eq!(f.inverse().is_ok(), rank == n)
        }
        if p == 1 {
            let x = f.solve(&int(S::Column(m), b)).unwrap();
            assert_eq!(x.value.shape(), S::Column(n));
            for i in 0..n {
                assert_eq!(x.value.get(i, 0), s.value.get(i, 0))
            }
        }
    }
}
#[test]
fn rank_tie_and_complex() {
    let a = Array::from_fn(S::Matrix(1, 2), D::ExactComplex, |_, j| {
        Ok(N::ExactComplex(i64::from(j == 0).into(), (j as i64).into()))
    })
    .unwrap();
    let b = Array::from_fn(S::Column(1), D::ExactComplex, |_, _| {
        Ok(N::small(D::ExactComplex, 1))
    })
    .unwrap();
    let f = Factor::new(&a, Default::default()).unwrap();
    assert_eq!(
        f.solve(&b).unwrap().value.to_string(),
        "[(1/2, 0), (0, -1/2)]"
    );
    for k in [52, 51, 50] {
        let t = 2f64.powi(-k);
        let a = Array::from_fn(S::Matrix(2, 2), D::Real, |i, j| {
            Ok(N::Real(if i != j {
                0.
            } else if i == 0 {
                1.
            } else {
                t
            }))
        })
        .unwrap();
        let b = Array::from_fn(S::Column(2), D::Real, |i, _| {
            Ok(N::Real(if i == 0 { 1. } else { t }))
        })
        .unwrap();
        let f = Factor::new(&a, Default::default()).unwrap();
        assert_eq!(f.rank, if k == 50 { 2 } else { 1 });
        assert_eq!(
            f.solve(&b).unwrap().value.get(1, 0).unwrap(),
            N::Real(if k == 50 { 1. } else { 0. })
        );
    }
}
#[test]
fn pivoting_and_multiple_columns() {
    let a = int(S::Matrix(3, 3), &[0, 2, 1, 1, 0, 3, 4, 1, 1]);
    let b = int(S::Matrix(3, 2), &[7, 1, 10, 3, 9, 1]);
    let factor = Factor::new(&a, Default::default()).unwrap();
    let solved = factor.solve(&b).unwrap();
    assert_eq!(solved.method, millrace_numerics::Method::PivotedLu);
    assert_eq!(solved.value.to_string(), "[[1, 0], [2, 0], [3, 1]]");
    assert!(solved.residual_squared.iter().all(|v| v.to_string() == "0"));
    assert!(
        factor
            .solve(&b)
            .unwrap()
            .value
            .equals(&solved.value)
            .unwrap()
    );
}
