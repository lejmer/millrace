//! Release probe. Keep the same matrix and right-hand side for warm and cold solves.
use millrace_numerics::{Array, Factor, Number, Shape};
use millrace_symbols::Domain;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, hint::black_box, time::Instant};
#[global_allocator]
static ALLOC: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;
fn sample<T>(name: &str, n: usize, count: usize, mut f: impl FnMut() -> T) {
    let start = Instant::now();
    let region = Region::new(ALLOC);
    for _ in 0..count {
        black_box(f());
    }
    let delta = region.change();
    let ns = start.elapsed().as_nanos() / (count as u128);
    println!(
        "{name:14} {n:4} {ns:10} ns {:8} allocations {:10} bytes",
        delta.allocations / count,
        delta.bytes_allocated / count
    );
    if name == "transpose" {
        assert_eq!(delta.allocations, 0)
    }
}
fn main() {
    for n in [4, 16, 64] {
        let shape = Shape::Matrix(n, n);
        let make = || {
            Array::from_fn(shape, Domain::Real, |i, j| {
                Ok(Number::Real(if i == j {
                    2.0
                } else if i == j + 1 {
                    1.0
                } else {
                    0.0
                }))
            })
            .unwrap()
        };
        let a = make();
        let b = Array::from_fn(Shape::Column(n), Domain::Real, |i, _| {
            Ok(Number::Real((i + 1) as f64))
        })
        .unwrap();
        sample("construct", n, 100, make);
        sample("transpose", n, 10000, || black_box(&a).transpose());
        sample("contract", n, 100, || a.contract(&b).unwrap());
        let factor = Factor::new(&a, Default::default()).unwrap();
        let cold = || {
            Factor::new(&a, Default::default())
                .unwrap()
                .solve(&b)
                .unwrap()
        };
        let warm = || factor.solve(&b).unwrap();
        let first = cold();
        let replay = warm();
        assert!(first.value.equals(&replay.value).unwrap());
        assert_eq!(first.residual_squared, replay.residual_squared);
        sample("factor+solve", n, 3, cold);
        sample("solve", n, 10, warm);
    }
}
