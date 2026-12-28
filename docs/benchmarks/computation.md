# Numerical execution measurements

Windows x86-64, Intel64 Family 6 Model 198 Stepping 2, 24 logical CPUs,
Rust 1.100.1, one compute worker. These are local baselines. Times include
allocator instrumentation and exclude compilation unless indicated.
The benchmark executables print raw measurements and assert their controls.

```sh
cargo bench --locked -p millrace-numerics --bench clocks
cargo bench --locked -p millrace-host --bench north
cargo test --locked -p millrace-frontend --test kernel_math llvm_batch -- --nocapture
cargo test --locked -p millrace-cli --test computation
```

## Two operational clocks

The [probe](../../crates/millrace-numerics/benches/clocks.rs) prices a
synthetic surface. There are two independent signed NIG drivers. Each
clock has deterministic drift 0.6 and independent gamma increments with
shape rate 5 per operational year and scale 0.08. The positive clock
runs at a fitted speed. Subtract the unit log moment from each return
exponent as a linear drift correction. Both drivers have tail parameter
14. The respective skew and scale parameters are (2, 0.27) and (3, 0.23)
before sign reversal. The numeraire is cash, spot is 100 and carry is zero.

Expiries start at three months with quarterly spacing. Log moneyness
starts at −0.38 with spacing 2π/(0.25 N). Each trial prices every strike
at each expiry. Damping is 1.5. Check the moment strip before selection.
One transform serves each expiry. Building rotations, phases, the two
frequency exponents, denominator reciprocals and scratch takes linear
work. One loss costs O(M N log N + M K) for M expiries and K strikes.
Changing only speed reuses frequency data. Changes to driver laws or
damping require new exponents. A new grid also needs new phase data.

After one warm fit, each of seven timed fits repeated exactly, including
loss and work count. Each made 33 objective calls, no heap allocations
and no reallocations. Bounds were 0.6 to 1.6 with tolerance 10⁻⁶.
Preparation is a separate single measurement. No random draws are used.

| N | M × K | Prepare | Prepared heap bytes | Median fit | Min–max fit |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2,048 | 4 × 64 | 199 µs | 198,656 | 4.65 ms | 4.52–4.98 ms |
| 4,096 | 8 × 128 | 273 µs | 401,408 | 25.58 ms | 25.01–27.05 ms |
| 8,192 | 16 × 256 | 575 µs | 819,200 | 125.75 ms | 124.61–181.13 ms |

The prepared heap includes scratch and fitted prices, 96 N + 8 M K bytes.
The previously generated target adds 8 M K bytes throughout fitting.
The finer control buffers are released before timing. A separate process
run reached a sampled peak working set of 8,032,256 bytes including
controls and executable pages. Windows peak counters were polled at
roughly 1 ms intervals, so the final interval may be missed.

Every fit recovered 1.1799999228 from planted speed 1.18. Against half
the frequency spacing and twice the cutoff the largest absolute price
difference was 2.14 × 10⁻¹⁴ or less. Nested direct quadrature at one
strike per size agreed within 10⁻⁷. The controls share the characteristic
exponent. A shifted Gaussian test independently checks the transform
against its closed form. The probe also checks decreasing nonnegative
calls. These checks do not prove a global minimisation or model identity.

The original phase-major prepared transform on this workload took
144.06 ms median at N = 8,192. Traversing contiguous blocks for large
cached transforms reduced the repeated strided reads. Small transforms
retain the phase-major order. Both orders give identical samples in
the regression test. The threshold is empirical and target dependent.

This measures a Janiform-scale **component** in isolation. It fits one
parameter with a tractable transform. It contains no feedback from
arrivals, scheduled news, market closures or historical estimation.
No timing for full Janiform calibration follows from these numbers.

## North from written functions

The [host probe](../../crates/millrace-host/benches/north.rs) runs
the five-module study against the checked-in chain. Five fresh processes
each did one cold study, 16 warm queries, one edit retaining the old
revision, then one pass per revision. Seed 42. Each of four comparisons
has the listed number of pairs. Counts include preparing the selected
functions, attempted starts including failures and returned values.
Rendering and export are excluded.

| Phase | Samples | Median | Min–max | Allocations / reallocations | Allocated bytes | Retained delta |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Load | 5 | 0.68 ms | 0.62–0.86 ms | 391 / 21 | 105,779 | 76,392 |
| Cold study | 5 | 4.21 ms | 4.02–4.27 ms | 9,147 / 937 | 2,362,589 | 1,207,383 |
| Warm query | 80 | 0.2 µs | 0.1–0.5 µs | 0 / 0 | 0 | 0 |
| Update and rebind | 5 | 2.29 ms | 2.12–2.56 ms | 8,276 / 895 | 974,938 | 488,828 |
| Open chain | 10 | 0.30 ms | 0.26–0.48 ms | 57 / 37 | 86,837 | 2,808 |
| Prepare and calibrate | 10 | 1.18 ms | 0.96–1.43 ms | 4,412 / 442 | 498,240 | 35,399 |
| 1,024 pairs | 10 | 1.78 ms | 1.71–2.27 ms | 33 / 0 | 9,572 | 476 |
| 8,192 pairs | 10 | 14.60 ms | 13.62–15.75 ms | 33 / 0 | 9,572 | 476 |

A separate run reached a sampled peak working set of 10,014,720 bytes.
Heap counts stay fixed across the eightfold increase in draws. The probe
checks stable query identity, both fitted volatilities within 0.001 and
the number of comparisons. The CLI tests check checkpoint replay,
held-out prices, failed publication and protected access.

At revision `cabdf2d` the two 8,192-pair measurements were 18.78 and
18.32 ms with 37 allocations totalling 12,140 bytes. After extracting
the changing operation indices, the same two timings in the first
comparison run were 13.65 and 13.85 ms. These are small, unpaired
samples. The [older fixed-form host](history.md#north-end-to-end) was
cheaper at both calibration and pricing. Its hand-coded derivatives,
model selection and preparation costs differ. Keep the extra work of
checking user functions at the study boundary. No compilation, plan
lookup, parsing or allocation is required per payoff. Retain the
valuation for repeated simulations.

## Native CPU check

The generated 19-row program compiled and linked via optimised Rust
in 291 ms in one run, 130,560 bytes on disk. Assembly contained eight
packed multiplies. All valid outputs agreed bit for bit with the portable
evaluator. The harness checks a partial final batch, mismatched lengths,
a contract fault and overflow. This qualifies the tested arithmetic
expression on this target. It gives no general SIMD speedup factor.

## Noisy calibration

The [volatility comparison](../../examples/numerics/README.md#fit-a-volatility-with-noisy-payoffs)
keeps the residual target, seed, candidate set and fresh verification
budget fixed. It measures the change in evaluations and precision when
replacing the raw payoff by a controlled one. A tied candidate set
exercises exhaustion. Neither demonstration is a confidence guarantee.
