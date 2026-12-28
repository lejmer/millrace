//! Synthetic two-clock return benchmark. All financial knowledge in this
//! probe is outside the numerical library. No market data or hidden RNG.
use millrace_numerics::statistics::{
    Failure, Settings,
    computation::{Method, Representation, Target},
    fourier::{Grid, Prepared},
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, time::Instant};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const DAMP: f64 = 1.5;
const START: f64 = -0.38;
const SPEED: f64 = 1.18;

type Complex = (f64, f64);

// NIG cumulant at sign * z, followed by a clock with deterministic
// drift and independent gamma increments. The positive-real square
// root and continuous logarithm are on the moment strip.
fn driver((x, y): Complex, sign: f64, beta: f64, delta: f64) -> Complex {
    let b = beta + sign * x;
    let a = 196. - b * b + y * y;

    assert!(a > 0.);

    let im = -2. * b * sign * y;
    let root = ((a.hypot(im) + a) * 0.5).sqrt();
    let re = delta * ((196. - beta * beta).sqrt() - root);
    let im = -delta * im / (2. * root);
    let real = 1. - 0.08 * re;
    let imag = -0.08 * im;

    assert!(real > 0.);

    (0.6 * re - 5. * real.hypot(imag).ln(), 0.6 * im - 5. * imag.atan2(real))
}

fn compensated(z: Complex, sign: f64, beta: f64, delta: f64) -> Complex {
    let drift = driver((1., 0.), sign, beta, delta).0;

    let (a, b) = driver(z, sign, beta, delta);

    (a - z.0 * drift, b - z.1 * drift)
}

#[derive(Clone, Copy)]
struct Frequency {
    positive: Complex,
    negative: Complex,
    denominator: Complex,
}

impl Frequency {
    fn new(u: f64) -> Self {
        let z = (1. + DAMP, u);
        let x = DAMP * (1. + DAMP) - u * u;
        let y = (2. * DAMP + 1.) * u;
        let norm = x * x + y * y;

        Self {
            positive: compensated(z, 1., 2., 0.27),
            negative: compensated(z, -1., 3., 0.23),
            denominator: (x / norm, -y / norm),
        }
    }

    fn value(self, speed: f64, t: f64) -> Complex {
        let re = t * (speed * self.positive.0 + self.negative.0);
        let im = t * (speed * self.positive.1 + self.negative.1);
        let m = re.exp();

        let (s, c) = im.sin_cos();

        let (a, b) = self.denominator;

        (m * (c * a - s * b), m * (c * b + s * a))
    }
}

struct Workspace {
    grid: Prepared,
    spectrum: Vec<Frequency>,
    scratch: Vec<Complex>,
    values: Vec<f64>,
}

impl Workspace {
    fn new(n: usize, du: f64) -> Self {
        let grid = Grid { start: START, frequency_step: du }.prepare(n, 24 * n).unwrap();
        let spectrum = (0..n).map(|i| Frequency::new(i as f64 * du)).collect();

        Self {
            grid,
            spectrum,
            scratch: vec![(0., 0.); n],
            values: vec![0.; n],
        }
    }

    fn surface(&mut self, speed: f64, quotes: &mut [f64], strikes: usize) -> Result<(), Failure> {
        for (i, slice) in quotes.chunks_exact_mut(strikes).enumerate() {
            let t = 0.25 * (i + 1) as f64;

            self.grid
                .invert(&mut self.scratch, &mut self.values, |j, _| Ok(self.spectrum[j].value(speed, t)))?;

            for (j, quote) in slice.iter_mut().enumerate() {
                let k = START + self.grid.step() * j as f64;

                *quote = 100. * self.values[j] * (-DAMP * k).exp();
            }
        }

        Ok(())
    }
}

fn run(n: usize, expiries: usize, strikes: usize) {
    let du = 0.25;

    // Halve frequency spacing, double cutoff. Compare on common strikes.
    let mut oracle = Workspace::new(4 * n, 0.5 * du);
    let mut refined = vec![0.; 2 * expiries * strikes];

    oracle.surface(SPEED, &mut refined, 2 * strikes).unwrap();

    let target: Vec<_> = refined.iter().step_by(2).copied().collect();

    drop((oracle, refined));

    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let mut work = Workspace::new(n, du);
    let mut model = vec![0.; target.len()];
    let cold = start.elapsed();
    let bytes = region.change().bytes_allocated;

    work.surface(SPEED, &mut model, strikes).unwrap();

    let error = model.iter().zip(&target).map(|(x, y)| (x - y).abs()).fold(0., f64::max);

    assert!(error < 1e-7, "{error}");

    for slice in model.chunks_exact(strikes) {
        assert!(slice.windows(2).all(|p| p[0] >= p[1] && p[1] >= 0.));
    }

    // Direct inversion at a shared strike with a different quadrature.
    // This exercises phase, damping, normalisation and frequency truncation.
    let k = START + work.grid.step() * (strikes / 2) as f64;

    let direct = Settings {
        lower: 0.,
        upper: 480.,
        tolerance: 1e-11,
        evaluations: 65537,
    }
    .try_integrate(|u| {
        let (a, b) = Frequency::new(u).value(SPEED, 0.25);

        Ok(a * (u * k).cos() + b * (u * k).sin())
    })
    .unwrap();

    let control = 100. * direct.value * (-DAMP * k).exp() / std::f64::consts::PI;

    assert!((model[strikes / 2] - control).abs() < 1e-7);

    let settings = Settings {
        lower: 0.6,
        upper: 1.6,
        tolerance: 1e-6,
        evaluations: 40,
    };

    let mut solve = || {
        settings
            .try_minimize(|speed| {
                work.surface(speed, &mut model, strikes)?;

                Ok(model.iter().zip(&target).map(|(x, y)| (x - y).powi(2)).sum())
            })
            .unwrap()
    };

    let reference = solve();

    assert!((reference.parameter - SPEED).abs() < 1e-6);

    let mut times = [0u128; 7];

    for ns in &mut times {
        let region = Region::new(ALLOCATOR);
        let start = Instant::now();
        let result = std::hint::black_box(solve());

        *ns = start.elapsed().as_nanos();

        let stats = region.change();

        assert_eq!((stats.allocations, stats.reallocations), (0, 0));
        assert_eq!(result, reference);
    }

    times.sort_unstable();

    println!(
        "{n} frequencies, {expiries} x {strikes} quotes, prepare {cold:?}, {bytes} B, error {error:.3e}, {reference:?}, ns {times:?}"
    );
}

fn main() {
    // Fixed-width labels identify the synthetic fixture and its declared law.
    let identity = |name: &str| {
        let mut id = [0; 32];

        id[..name.len()].copy_from_slice(name.as_bytes());

        id
    };

    let target = Target {
        revision: identity("two-clock-nig-v1"),
        measure: identity("compensated"),
        numeraire: identity("cash"),
    };

    let strip = identity("damped exponential moment");

    let admissible = |beta: f64, sign: f64, delta: f64| {
        let b = beta + sign * (1. + DAMP);

        b.abs() < 14. && 0.08 * delta * ((196. - beta * beta).sqrt() - (196. - b * b).sqrt()) < 1.
    };

    let alternatives = [Representation {
        target,
        method: Method::Fourier,
        premises: Box::new([strip]),
        implementation: run,
    }];

    let choice = target
        .select(&[Method::Analytic, Method::Fourier], &alternatives, |key| {
            *key == strip && admissible(2., 1., 0.27) && admissible(3., -1., 0.23)
        })
        .unwrap();

    for (n, m, k) in [(2048, 4, 64), (4096, 8, 128), (8192, 16, 256)] {
        (choice.implementation)(n, m, k)
    }
}
