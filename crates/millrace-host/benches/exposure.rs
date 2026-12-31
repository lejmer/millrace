//! Bound disclosure scratch independently of the size of the protected set.
use millrace::empirical::{
    Dataset, Missing,
    exposure::{Disclosure, Registration, Reservation, reserve},
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn main() {
    println!("phase,n,ns,allocations,reallocations,requested,net");

    for n in [32, 4096, 65536] {
        let dir = tempfile::tempdir().unwrap();

        let data = Dataset {
            adapter: 1,
            independent_holdout: true,
            vintage: "v".into(),
            population: "p".into(),
            unit: "int".into(),
            predictor: "x".into(),
            outcome: "y".into(),
            horizon: 1,
            split: n,
            as_of: n * 2,
            missing: Missing::Reject,
            decisions: (0..n).map(|t| t * 2).collect(),
            features: vec![],
            labels: vec![],
        };

        let registration = Registration {
            series: "daily".into(),
            protocol: "fixed".into(),
            authority: "fixture".into(),
        };

        for (phase, id, expected) in [
            ("reserve", 1, Disclosure::Registered),
            ("replay", 1, Disclosure::Registered),
            ("reuse", 2, Disclosure::Reused),
        ] {
            let region = Region::new(ALLOCATOR);
            let start = Instant::now();
            let status = reserve(dir.path(), &registration, &data, 0, [id; 32]).unwrap();
            let elapsed = start.elapsed().as_nanos();
            let stats = region.change();

            assert_eq!(status, expected);
            assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
            assert!(stats.bytes_allocated < 32768);

            println!(
                "{phase},{n},{elapsed},{},{},{},0",
                stats.allocations, stats.reallocations, stats.bytes_allocated
            );
        }

        let entry = dir.path().read_dir().unwrap().next().unwrap().unwrap();

        assert_eq!(entry.metadata().unwrap().len(), 2 * (81 + n * 8));

        if n == 4096 {
            long_history(dir.path(), &registration, &data);
        }
    }
}

fn long_history(root: &std::path::Path, registration: &Registration, data: &Dataset) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    for id in 3..=64 {
        assert_eq!(reserve(root, registration, data, 0, [id; 32]).unwrap(), Disclosure::Reused);
    }

    let path = root.read_dir().unwrap().next().unwrap().unwrap().path();
    let before = path.metadata().unwrap().len();

    for (phase, limit) in [("retry64", usize::MAX), ("cancel64", 8)] {
        let checks = AtomicUsize::new(0);
        let cancel = || checks.fetch_add(1, Ordering::Relaxed) == limit;

        let reservation = Reservation {
            request: [1; 32],
            observer: 0,
            reused: false,
            stop: &cancel,
        };

        let region = Region::new(ALLOCATOR);
        let start = Instant::now();
        let result = reservation.commit(root, registration, data, &Default::default());
        let elapsed = start.elapsed().as_nanos();

        if limit == usize::MAX {
            assert_eq!(result.unwrap(), Disclosure::Registered);
        } else {
            assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        }

        let stats = region.change();

        assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
        assert!(stats.bytes_allocated < 32768);
        assert_eq!(before, path.metadata().unwrap().len());

        println!(
            "{phase},4096,{elapsed},{},{},{},0",
            stats.allocations, stats.reallocations, stats.bytes_allocated
        );
    }
}
