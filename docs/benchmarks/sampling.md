# M10.5b3 · Sampling ordinary functions

Run from the workspace root on the same machine as the [clock control](clocks.md).

```sh
cargo run --locked --release -p millrace-frontend --example sampling
cargo run --locked --release -p millrace-frontend --example clocks
```

The [probe](../../crates/millrace-frontend/examples/sampling.rs) scales
the [trader program](../language/examples/samplers.mr). Each trader has
a Pareto appetite. On each tick a shared Box–Muller shock drives an
independent Bernoulli and a conditional integer order-size function.
There are four primitive inputs per handler. Sharing synchronizes the
values across traders. Each activation still evaluates its own transform.

Windows x86-64, Intel family 6 model 198, 24 logical CPUs, Rust 1.100.1,
one simulation worker, release, locked dependencies, instrumented system
allocator. Three interleaved process runs of the pre-change clocks
(`2056d1a`), current clocks and sampling. Medians in milliseconds.
The peak working set sampled every 10 ms over the entire sampling process
was 151.8–152.0 MB, including both schedules, checkpoints and restore.
Allocation counts below measure traffic, not retained memory.

## Same path with two schedules

Build includes a fresh standard workspace, binding, planning and member
creation. Start prepares the VM and runs tick zero. The measured loop
advances five more seconds, hashing both committed columns each second.
Trace collection and file export are off. Grouped runs first at each size.

| Traders | Schedule | Build | Start | Loop | Loop allocations | Checkpoint bytes |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | Grouped | 1.299 | 0.117 | 0.021 | 0 | 164 |
| 1 | Scalar | 0.452 | 0.017 | 0.016 | 0 | 164 |
| 1,000 | Grouped | 1.316 | 2.716 | 12.992 | 0 | 11,155 |
| 1,000 | Scalar | 1.522 | 3.351 | 12.872 | 830 | 33,135 |
| 10,000 | Grouped | 11.667 | 29.464 | 127.040 | 0 | 110,155 |
| 10,000 | Scalar | 10.540 | 29.728 | 132.479 | 8,330 | 330,135 |
| 100,000 | Grouped | 103.639 | 288.720 | 1,380.245 | 0 | 1,100,157 |
| 100,000 | Scalar | 109.567 | 307.458 | 1,408.959 | 83,327 | 3,300,139 |

At 100,000 traders the loop ranged from 1.325 to 1.396 s grouped and
1.324 to 1.429 s scalar. The ranges overlap. The grouped loop allocated
and reallocated zero bytes over 500,000 activations. The scalar loop
allocated 17,140,992 bytes with zero reallocations. Build used 1,585
allocations, 200 reallocations and 10,674,041 bytes under either schedule.
Grouped startup used 56 allocations, 54 reallocations and 73,490,700
bytes. Scalar startup used 33,386, 69 and 92,486,636 respectively.

Every pair agreed on the state digest. Each schedule restored its own
checkpoint and matched the uninterrupted state at second six. Tests
also swap named components, reject incompatible coupling and compare
checkpoint bytes around a failed contract. These checks cover one pinned
numerical environment. They do not establish bitwise portability of
transcendental functions across platforms.

## Existing clock workload

At 100,000 traders through tick 100 the existing grouped control delivered
108,819 messages and produced a 3,123,212-byte checkpoint on both builds.
Median compilation went from 28.768 to 28.907 ms. Allocation traffic grew
from 967 allocations, 139 reallocations and 6,584,073 bytes to 1,038,
152 and 6,612,010 respectively. This includes indexing a second embedded
module. Execution took 148.506 ms (144.794–153.126) before and 152.795 ms
(142.649–160.814) after with identical allocation traffic of 15,115
allocations, 94 reallocations and 82,328,568 bytes. Scalar medians were
172.663 and 167.477 ms. The two programs exercise different economics.
Use the clock pair for regression comparisons.

Keep grouped scheduling and precomputed component addresses. The
allocation result applies to this workload. Non-unit real intervals
use exact rational interpolation and can allocate. Variable-size results,
other schedules and archive writers also require separate measurements.
