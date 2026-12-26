# Singleton creation costs

Build the [payroll model](../language/examples/owners.mr) with 2, 32
and 512 explicitly written instances of one type. Each starts with
10 SEK, a regular payment of 3 SEK and the 1 SEK default. The probe
checks the number of resolved owners. Reproduce from the repository root.

```sh
cargo run --locked --release -p millrace-frontend --example probe -- owners
cargo test --locked -p millrace-frontend --test economy
```

Windows x64, pinned MSVC Rust toolchain, instrumented system allocator.
21 repetitions per row. Cold includes workspace update, parsing, indexing,
binding, creation routine compilation and evaluation. Source construction
and the existing standard library snapshot are outside the timed region.
Warm repeats the immutable economy query. Allocation totals and net live
bytes come from the last trial. Teardown is timed separately. Live bytes
include the new workspace, its syntax and caches. This probe excludes
the run manifest, dynamic plan, kernel preparation and runtime.

| Explicit owners | Cold median | Cold p95 | Median drop | Allocations | Bytes allocated | Net live bytes |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 131 µs | 200 µs | 15 µs | 782 | 130,013 | 58,348 |
| 32 | 481 µs | 639 µs | 53 µs | 1,858 | 463,345 | 183,868 |
| 512 | 4.72 ms | 5.54 ms | 463 µs | 19,125 | 5,878,485 | 2,219,808 |

Warm medians were 200 ns with zero allocations at all three sizes.
The first implementation rebuilt formal port tables and allocated
initialization scratch on every instance. With identical generated
inputs it made 796, 2,742 and 33,929 allocations respectively, using
128,341, 562,953 and 7,598,573 cumulative bytes. Reusing the signature
and scratch adds a small fixed cost at two owners. Net retained bytes
were unchanged. Concurrent builds and timer resolution limit timing
comparisons. No elapsed speedup or peak RSS claim follows.

With fixed definitions and bounded expression work, ordered maps cost
O(n log n) for n explicit declarations. Per-owner configuration,
source and resolved bindings require O(n) retained storage. Scratch
for each distinct actor program can be reused across owners. Run
selection still builds per-installation bindings and routes. M10.5a3
needs shared layouts and separate measurements before applying this
design to a large population.

The tests compare Rust and text projections, emitted and reordered
source, owner-local balances and independent role state. They check
exact restart under the same plan and reject an unauthorised debit
without committing the failed batch. The [circulation probe](circulation.md)
remains a separate control for long runs.
