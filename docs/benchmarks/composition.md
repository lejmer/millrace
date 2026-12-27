# Model composition in Sundvik

These measurements cover [the original composition change](https://github.com/lejmer/millrace/tree/8be1d7c09fa5dc0c62349789f8226f59e9ed0c3f/examples/sundvik).
For the sector modules and new actor identities see the [current measurements](sundvik.md#cost-and-replay).

The previous [Sundvik](../../examples/sundvik/README.md) at
[5c0abc9](https://github.com/lejmer/millrace/tree/5c0abc9b730c172c41e7d79514dd523d2fdbf6a1/examples/sundvik)
calculated spending and order activity inside the mechanisms. The revised
source reads a persistent investor model and an activation-local checkout
decision. The annual baseline still has 10,000 residents, seed 17, group
and replicate zero, a microsecond clock and 108,343 accepted steps.

## Measurements

Windows x64, Intel family 6 model 198, 24 logical CPUs, Rust 1.100.1 MSVC,
release profile, one CLI process at a time. Use the same binary for both
source trees. Pass each tree's entry file to the commands below.

```sh
millrace check FILE -q
millrace simulate FILE --through 0 -q
millrace simulate FILE --through 31535999999999 --tables series,payments,final_balances,final_state,positions,trades,trade_events,orders,institutional_events,credit_desks,open_loans,workshops -o FRESH_DIRECTORY -q
```

Time fresh processes from launch to exit. For the annual measurement use
[the Sundvik harness](sundvik.py) with the corresponding entry path for
each tree. Alternate which tree goes first. Discard one warmup per tree.
Time excludes post-run hashing. Peak working set uses the Windows process
counter sampled at 25 ms intervals.

| Selection | Annual seconds | Median | Peak MiB |
| --- | --- | ---: | ---: |
| Previous source | 3.142, 2.942, 2.965, 3.319 | 3.054 | 43.33 |
| Composed source | 3.578, 3.144, 3.067, 2.889 | 3.106 | 43.11 |

The median difference is 1.7% and the ranges overlap. The composed
median corresponds to about 34,900 accepted steps per second including
compilation and export. All 21 Parquet tables matched by SHA-256 across
both layouts and repeats, totalling 3,040,617 bytes per year.

An initial comparison using the previous release binary and an earlier
version of the composed example gave 3.065 and 3.351 seconds respectively
(three samples each). January took 0.442 and 0.490 seconds for 7,282 steps.
Holding the binary fixed and alternating run order gave 3.129 and 3.205
seconds over six annual samples. The final example passes the investor's
intensity directly to the process clock, removing an intermediate definition.
The table reports that final comparison. The timings do not establish a
speedup or isolate the cost of a single VM instruction.

## Compilation and storage

Median wall time across seven fresh checks after warmup was 69.1 ms for
the original project, 76.5 ms for the composed project with the original
two experiments, and 106.1 ms with the additional RentBuffer comparison.
For the middle case omit only the final RentBuffer declaration. Running
through tick zero, which selects one experiment and initializes the town,
took 57.3 and 56.4 ms respectively for the original and full composed trees
(five samples after warmup). These are separate process measurements.
They do not isolate steady-state execution, compiler heap allocations,
allocator call counts or tail latency.

Expansion is per reachable lexical use and selected role variant. Binding
walks the member dependencies in each use and retains qualified definition,
source and output identities. Identical direct arguments can reuse the
parent's memoized demand. Models with private state add state columns per
population member. A local checkout decision adds routine entries to the
shared plan, with no scheduler event or per-member instance object. A
substitution selects a distinct compiled role only where requested.
