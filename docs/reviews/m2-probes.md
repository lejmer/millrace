# Reproducing the M2 architecture review

These four probes characterise [d42dfc4](https://github.com/lejmer/millrace/commit/d42dfc497a86a2c0161d1e48d2777f8a778596a1).
They include deliberate misuse of the lower-level accounting API and
departures from the example's trusted driver. A passing assertion here
means the observation reproduced. The [review](m2.md) describes the
desired behaviour for future regression tests.

In a disposable checkout of that revision, place the Rust block below
in `crates/millrace/tests/review.rs` and run

```sh
cargo test --locked --release -p millrace --test funding --test replay --test review -- --nocapture --test-threads=1
```

The existing funding and replay suites passed (10 and 4 tests). The
four probes reproduced the following results on Windows x86-64 MSVC,
Rust 1.100.1, Intel Core Ultra 9 275HX, one worker. The locked
`stats_alloc` 0.1.10 came from a local source override. The system
allocator was instrumented. CPU affinity and background load were
uncontrolled.

- `loan` showed 4,000 minor units of principal after an abandoned
  transfer and after a rejected credit. Cash retained its opening value.
- `binding` found a changed input and a missing activation at commit 3
  relative to the reference. Each edited history matched its own restore.
- `notice` found different next instants at commit 5. The reported
  difference was delivery 104 at commit 6, second 57,720 versus 57,780.

## Cost of a shared numerical history

`scale` runs the same one-row shortfall kernel repeatedly on its initial
zero inputs. No settlements, edits, random draws, I/O or suffix work.
This isolates history length. Each child shares its parent's checkpoint.
Comparison traverses two equal histories all the way to the end.

Wall time in microseconds, median (minimum–maximum) across seven calls
after an untimed allocation pass. Each timed capture and branch includes
dropping the result. Setup, prefix generation and the prebuilt comparison
child are outside the timed regions.

| Activations | Checkpoint bytes | Capture | Branch | Compare |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 12,144 | 1.8 (1.7–2.3) | 94.1 (87.1–100.6) | 233.1 (215.3–386.0) |
| 10,000 | 120,144 | 67.2 (65.2–70.8) | 867.6 (856.8–1,132.4) | 2,299.3 (2,118.0–3,183.8) |
| 100,000 | 1,200,144 | 461.3 (445.2–478.6) | 8,670.9 (8,539.7–10,106.9) | 21,796.1 (21,316.3–25,774.6) |

Capture requested the checkpoint length plus 40 bytes in two allocations.
One branch requested 1,478 bytes in 38 allocations and one comparison
2,524 bytes in 68 allocations at every size. No measured phase reallocated.
These are allocation totals. The parent still holds its 12 bytes per
activation and the checkpoint holds a separate copy. The child's extra
journal budget is zero. Peak process memory, concurrent children, large
populations and tail latency remain unmeasured by this probe.

## Probe source

```rust
#[path = "../examples/replay/driver.rs"]
mod driver;
#[path = "../examples/funding/facility.rs"]
mod facility;
#[path = "../examples/settlement/scenario.rs"]
pub mod scenario;
use facility::DEBT;
use millrace::{ColumnId, OpeningBalances, ScalarValue, Selection, compile_settlement};
use millrace_accounting::{Ledger, LoanBook, PostingError};
use scenario::{AMOUNT, C7, CASH, CHECKER, DUE, FUND};

type ResultT = Result<(), Box<dyn std::error::Error>>;

#[test]
fn loan() -> ResultT {
    for invalid in [false, true] {
        let mut ir = facility::build(60, 1)?;
        let opening = if invalid { i64::MAX } else { 6000 };
        ir.ledger
            .as_mut()
            .unwrap()
            .accounts
            .get_mut(&FUND)
            .unwrap()
            .opening_minor = opening;
        let p = compile_settlement(&ir)?;
        let l = ir.ledger.as_ref().unwrap();
        let o = OpeningBalances::bind(&p, l.currency, l.openings())?;
        let slot = p.advance_slot(DEBT).unwrap();
        let at = p.advances()[slot.index()].request_delivery(&p).available;
        let mut cash = Ledger::new(&o);
        let mut debt = LoanBook::new(&p);
        if invalid {
            assert!(matches!(
                cash.stage_with_draws(at, &[slot], &mut debt),
                Err(PostingError::BalanceOverflow(FUND))
            ));
        } else {
            let _aborted = cash.stage_with_draws(at, &[slot], &mut debt)?;
        }
        debt.publish();
        println!(
            "invalid={invalid} cash={:?} debt={:?}",
            cash.balance(CHECKER, FUND),
            debt.loan(DEBT)
        );
        assert_eq!(debt.loan(DEBT).unwrap().principal_minor, 4000);
        assert_eq!(cash.balance(CHECKER, FUND), Some(opening));
    }
    Ok(())
}

#[test]
fn binding() -> ResultT {
    let ir = facility::build(120, 1)?;
    facility::experiment(&ir, 1, |context| {
        let mut reference = context.start(1, 128)?;
        for _ in 0..3 {
            assert!(driver::step(&mut reference)?);
        }
        assert_eq!(facility::shortfall(&reference), Some(4000));
        for edit in [true, false] {
            let mut r = context.start(1, 128)?;
            for _ in 0..2 {
                assert!(driver::step(&mut r)?);
            }
            let mut p = r.stage_next(u64::MAX)?.unwrap();
            assert_eq!(p.pending().balance(CHECKER, FUND), Some(6000));
            assert!(p.pending().inbox(CHECKER, DUE).next().is_some());
            if edit {
                p.edit(ColumnId(CASH.0), 0, ScalarValue::Integer(10000))?;
                p.edit(ColumnId(AMOUNT.0), 0, ScalarValue::Integer(10000))?;
                p.commit_checked(Selection::Dense { start: 0, count: 1 })?;
            } else {
                p.commit();
            }
            let restored = context.restore(&r.checkpoint(), 128)?;
            let expected = if edit { Some(0) } else { None };
            assert_eq!(facility::shortfall(&r), expected);
            assert_eq!(facility::shortfall(&restored), expected);
            assert_eq!(r.settlement().outstanding(DEBT), Some(4000));
            assert!(r.first_divergence(&restored)?.is_none());
            println!(
                "edit={edit} reference={:?}",
                reference.first_divergence(&r)?
            );
        }
        Ok(())
    })
}

#[test]
fn notice() -> ResultT {
    let a = facility::build(60, 1)?;
    let mut b = facility::build(60, 1)?;
    b.ledger
        .as_mut()
        .unwrap()
        .claims
        .get_mut(&C7)
        .unwrap()
        .notice
        .as_mut()
        .unwrap()
        .available
        .second += 60;
    facility::experiment(&a, 1, |ca| {
        facility::experiment(&b, 1, |cb| {
            let mut x = ca.start(1, 128)?;
            let mut y = cb.start(1, 128)?;
            for i in 1..=6 {
                assert!(driver::step(&mut x)?);
                assert!(driver::step(&mut y)?);
                if i == 5 {
                    assert_ne!(x.settlement().next_instant(), y.settlement().next_instant());
                    assert!(x.first_divergence(&y)?.is_none());
                }
                if i == 6 {
                    println!("{:?}", x.first_divergence(&y)?.unwrap());
                }
            }
            Ok(())
        })
    })
}

use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
#[global_allocator]
static ALLOCATOR: &StatsAlloc<std::alloc::System> = &INSTRUMENTED_SYSTEM;

#[test]
fn scale() -> ResultT {
    use std::{hint::black_box, time::Instant};
    let model = facility::build(60, 1)?;
    facility::experiment(&model, 1, |context| {
        for n in [1000, 10000, 100000] {
            let mut r = context.start(1, n * 12)?;
            for _ in 0..n {
                r.activate(Selection::Dense { start: 0, count: 1 })?;
            }
            let cp = r.checkpoint();
            let child = context.branch(&cp, 2, 0)?;
            let region = Region::new(ALLOCATOR);
            drop(r.checkpoint());
            let capture_alloc = region.change();
            let region = Region::new(ALLOCATOR);
            drop(context.branch(&cp, 3, 0)?);
            let branch_alloc = region.change();
            let region = Region::new(ALLOCATOR);
            assert!(r.first_divergence(&child)?.is_none());
            let compare_alloc = region.change();
            println!(
                "n={n} allocation calls, bytes, reallocations {:?}",
                [capture_alloc, branch_alloc, compare_alloc].map(|s| (
                    s.allocations,
                    s.bytes_allocated,
                    s.reallocations
                ))
            );
            let mut samples = [Vec::new(), Vec::new(), Vec::new()];
            for _ in 0..7 {
                let t = Instant::now();
                drop(black_box(r.checkpoint()));
                let capture = t.elapsed().as_nanos();
                let t = Instant::now();
                drop(black_box(context.branch(&cp, 3, 0)?));
                let branch = t.elapsed().as_nanos();
                let t = Instant::now();
                assert!(black_box(r.first_divergence(&child)?).is_none());
                let compare = t.elapsed().as_nanos();
                for (set, time) in samples.iter_mut().zip([capture, branch, compare]) {
                    set.push(time);
                }
            }
            println!(
                "n={n} bytes={} [capture,branch,compare] ns {:?}",
                cp.as_bytes().len(),
                samples.map(|mut s| {
                    s.sort();
                    [s[0], s[3], s[6]]
                })
            );
        }
        Ok(())
    })
}
```
