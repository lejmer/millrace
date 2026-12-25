//! Compare copying and chunk sharing in isolation. No runtime snapshot API.
use std::alloc::System;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const ROWS: usize = 1 << 20;
const CHILDREN: usize = 8;
const OPENING: i64 = 100;

#[derive(Clone, Copy, Debug)]
enum Edits {
    None,
    Endpoints,
    Dense,
}

// Each child transfers a different amount. Keep the parent and all siblings
// live across both passes, including the worst case of all pages detached.
fn transfer(rows: &mut [i64], amount: i64) {
    for [debit, credit] in rows.as_chunks_mut::<2>().0 {
        *debit -= amount;
        *credit += amount;
    }
}

trait Balances: Clone {
    fn open() -> Self;

    fn apply(&mut self, edits: Edits, amount: i64);

    fn rows(&self) -> impl Iterator<Item = &i64>;

    fn verify(&self, edits: Edits, change: i64) {
        let mut count = 0;

        for (i, &value) in self.rows().enumerate() {
            let affected = match edits {
                Edits::None => false,
                Edits::Endpoints => i == 0 || i == ROWS - 1,
                Edits::Dense => true,
            };

            let delta = if !affected {
                0
            } else if i.is_multiple_of(2) {
                -change
            } else {
                change
            };

            assert_eq!(value, OPENING + delta);
            count += 1;
        }

        assert_eq!(count, ROWS);
    }
}

impl Balances for Vec<i64> {
    fn open() -> Self {
        vec![OPENING; ROWS]
    }

    fn apply(&mut self, edits: Edits, amount: i64) {
        match edits {
            Edits::None => {}
            Edits::Endpoints => {
                self[0] -= amount;
                self[ROWS - 1] += amount;
            }
            Edits::Dense => transfer(self, amount),
        }
    }

    fn rows(&self) -> impl Iterator<Item = &i64> {
        self.iter()
    }
}

#[derive(Clone)]
struct Pages<const N: usize>(Vec<Arc<[i64; N]>>);

impl<const N: usize> Balances for Pages<N> {
    fn open() -> Self {
        assert!(ROWS.is_multiple_of(N) && N.is_multiple_of(2));

        Self((0..ROWS / N).map(|_| Arc::new([OPENING; N])).collect())
    }

    fn apply(&mut self, edits: Edits, amount: i64) {
        match edits {
            Edits::None => {}
            Edits::Endpoints => {
                Arc::make_mut(&mut self.0[0])[0] -= amount;
                Arc::make_mut(&mut self.0[ROWS / N - 1])[N - 1] += amount;
            }
            Edits::Dense => {
                for page in &mut self.0 {
                    transfer(Arc::make_mut(page).as_mut_slice(), amount);
                }
            }
        }
    }

    fn rows(&self) -> impl Iterator<Item = &i64> {
        self.0.iter().flat_map(|page| page.iter())
    }
}

fn measure<T>(operation: impl FnOnce() -> T) -> (T, Stats, f64) {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(operation());
    let us = start.elapsed().as_secs_f64() * 1e6;

    (result, region.change(), us)
}

fn sample<B: Balances>(edits: Edits) -> ([Stats; 3], [f64; 5]) {
    let all = Region::new(ALLOCATOR);

    let (parent, base, open) = measure(B::open);

    let (mut children, copies, fork) =
        measure(|| std::array::from_fn::<_, CHILDREN, _>(|_| black_box(&parent).clone()));

    let mut write = || {
        for (i, child) in children.iter_mut().enumerate() {
            child.apply(edits, i as i64 + 1);
            black_box(child);
        }
    };

    let ((), dirty, first) = measure(&mut write);

    let ((), repeated, second) = measure(write);

    assert_eq!(repeated, Stats::default());

    for (i, child) in children.iter().enumerate() {
        child.verify(edits, 2 * (i as i64 + 1));
    }

    parent.verify(Edits::None, 0);

    let ((), _, teardown) = measure(|| drop((children, parent)));

    let total = all.change();

    assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    assert_eq!(total.allocations, total.deallocations);

    ([base, copies, dirty], [open, fork, first, second, teardown])
}

fn compare<B: Balances>(layout: &str, edits: Edits) {
    let (traffic, _) = sample::<B>(edits);

    let mut phases = [[0.; 7]; 5];

    for i in 0..7 {
        let (current, times) = sample::<B>(edits);

        assert_eq!(traffic, current);

        for (samples, time) in phases.iter_mut().zip(times) {
            samples[i] = time;
        }
    }

    let bytes = traffic.map(|s| s.bytes_allocated - s.bytes_deallocated);
    let calls = traffic.map(|s| s.allocations);

    println!("{layout} {edits:?} parent/fork/dirty bytes={bytes:?} allocations={calls:?}");

    for (name, mut times) in ["open", "fork", "first", "second", "drop"].into_iter().zip(phases) {
        times.sort_by(f64::total_cmp);
        println!("{name}_us={times:.2?}");
    }
}

fn main() {
    for edits in [Edits::None, Edits::Endpoints, Edits::Dense] {
        compare::<Vec<i64>>("contiguous", edits);
        compare::<Pages<512>>("4KiB", edits);
        compare::<Pages<8192>>("64KiB", edits);
    }
}
