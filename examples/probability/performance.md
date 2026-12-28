# Pricing and finite enumeration costs

Run the [probe](../../crates/millrace-frontend/examples/probability.rs)
from the repository root.

```sh
cargo run --locked --release -p millrace-frontend --example probability
```

Baseline `0239a5f4` plus this example. Rust 1.100.1, Windows x86-64,
Intel family 6 model 198 stepping 2, one worker. Three process launches,
seven repetitions per case. Tables give the median of the three run medians.
The program prints individual run ranges. The shared machine was unpinned,
so small timing differences are inconclusive. The allocator was instrumented
in all cases. Its counters add work to allocation-heavy paths.

## Estimates with randomization and standard errors

The same Millrace estimator runs 64 independent seed configurations (0–63),
each using 256 random shifts and 64 lattice points with generators [1, 39].
That is 1,048,576 [payoffs](README.md#share-a-checked-sampler-between-simulation-and-pricing)
per batch. The Rust reference supplies the response directly. It shares the
estimator, so this measures execution differences and checks replay.
Every specialized kernel must reproduce each reference mean and standard
error bit for bit. The reference pass precedes timing. The first call of
each specialized evaluator is included in its first batch.

| Response | Kernel operations | Median ms | Range of run medians in ms |
| --- | ---: | ---: | ---: |
| Native Rust | — | 10.87 | 10.76–10.97 |
| Direct | 6 | 22.84 | 22.62–23.93 |
| Generic callback | 6 | 22.83 | 22.58–23.61 |
| Direct with sampler contract | 15 | 35.12 | 34.12–37.31 |
| Generic callback with sampler contract | 15 | 34.52 | 33.92–39.98 |

No allocation or reallocation was recorded in any of these batches.
The checked callback took about 0.54 ms per 16,384-point estimate.
This is a useful scale for interactive experiments on this payoff.
A real calibration also pays for the model, search, data, derivatives
and error targets. This experiment measures none of those additional
costs. The two contract variants reject both U endpoints.

## Scalar evaluation in isolation

Time in milliseconds on permuted midpoint grids. Coordinates and reference
answers are independent of the execution path. A complete untimed pass
compares every price bit for bit with Rust and warms the worker. Timed
passes check the accumulated price. One prepared worker is reused per
path. The VM timings include entry, argument wrapping and result extraction.

| Execution | 1,024 | 16,384 | 65,536 | Allocated bytes per price |
| --- | ---: | ---: | ---: | ---: |
| Rust | 0.001 | 0.022 | 0.087 | 0 |
| Kernel direct | 0.012 | 0.190 | 0.794 | 0 |
| Kernel callback | 0.012 | 0.202 | 0.823 | 0 |
| Kernel checked | 0.022 | 0.325 | 1.354 | 0 |
| Kernel checked callback | 0.029 | 0.444 | 1.724 | 0 |
| VM direct | 0.227 | 3.671 | 15.176 | 0 |
| VM callback | 0.309 | 4.661 | 19.086 | 0 |
| VM checked | 0.364 | 5.604 | 22.741 | 0 |
| VM checked callback | 0.493 | 7.709 | 30.450 | 0 |
| VM record per price | 0.501 | 7.834 | 30.695 | 352 |
| VM precomputed record | 0.305 | 5.334 | 21.391 | 0 |

The isolated checked callback took 1.36–1.81 ms at the largest size,
versus 1.34–1.42 ms for checked direct calls. The batch timings overlap.
The experiment does not establish zero abstraction overhead. The record
case costs two allocations per price, 22 MiB of cumulative traffic for
65,536 prices. Precomputing the constant in the verified VM image removes
that traffic. Both record paths still fail kernel specialization.

The first workspace setup took 140–158 µs, first selection 2.66–2.71 ms,
subsequent selections 76–184 µs, VM setup 1.7–9 µs and kernel setup
9.5–18 µs. Setup excludes building the Rust executable. The three grids
occupy 1.27 MiB together. The largest observed whole-process peak working
set was 9.60 MiB (Windows peak counter polled every 20 ms). This includes
compiler and harness memory. Phase-specific peaks were not measured.
The estimator streams points through fixed scratch, while grid storage
grows linearly only for this comparison.

## Small exact calculations

Each VM case runs once for validation and then in seven batches of
1,000 checked invocations. Traffic is cumulative per invocation.

| Case | Median µs | Allocation calls including reallocations | Bytes allocated |
| --- | ---: | ---: | ---: |
| Shared variance | 3.89 | 10 | 1,816 |
| Independent variance | 16.79 | 70 | 12,432 |
| Two equivalence checks | 14.21 | 40 | 7,208 |
| Two-step maximum via scan | 40.11 | 286 | 53,680 |

Use these cases as small exact references. The path example alone shows
why enumerating paths with general VM records is unsuitable for a large
pricing loop. For repeated work, specialize the generator and observable
together. The next performance test should require immutable record fields
and known function targets to specialize with the same checks and no
per-point allocation. Keep observable failures and replay as acceptance
criteria alongside speed.
