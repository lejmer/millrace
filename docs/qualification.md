# Cross-machine qualification

[Qualification](../.github/workflows/qualification.yml) runs at 02:17 UTC
on the default branch, on manual dispatch, and for pull requests changing
the workflow or its reconstruction script. Other PRs can run the
[regular checks](ci.md) without waiting for the release suite.

Each x64 producer builds the locked release workspace, runs its tests and
doctests, then runs the opt-in measurements serially. Look at individual
test output for allocations and elapsed time. Hosted machines vary.
These runs check correctness and expose changes worth measuring under
controlled conditions. They do not establish a performance baseline.

Each producer sends the other host three sealed studies and one settlement
checkpoint. A fresh runner downloads its own operating system's executables
from this run and only the other system's exchange files. It checks out
only the independent Python verifier. It has no original CSV or model
files in its working tree. Artifacts expire after three days.

| Input | Criterion on the receiving host |
| --- | --- |
| Inventory | Check the pinned bytes and recompute lost sales from the versions available at the time. |
| North | Recompute the forecast scores from the embedded prices. |
| Sundvik | Replay the annual comparison, check the intervention and reconcile the reported effects. |
| Settlement | Restore a one-lane checkpoint with pending work at width 64. Verify continuation and branching against uninterrupted execution. |

A green exchange is evidence for these fixtures in both directions. It
does not qualify every research route, publication failure or external
provider. The [safety review](reviews/m109.md) tracks that wider decision.

## Reproduce the exchange

On both hosts build the two tools from the same commit.

```sh
cargo build --locked --release -p millrace-cli --bin millrace -p millrace --example replay
```

On the sending host choose a fresh directory name. Use Python 3.13 with
assertions enabled. Append `.exe` to executable paths on Windows.

```sh
python -X utf8 -B docs/benchmarks/reconstruct.py target/release/millrace --capture exchange
target/release/examples/replay save exchange/settlement.checkpoint
```

Transfer the three `.mrb` files and the checkpoint. Run these commands
on the receiving host with the native tools and the transferred directory.

```sh
python -X utf8 -B docs/benchmarks/reconstruct.py target/release/millrace exchange
target/release/examples/replay resume exchange/settlement.checkpoint
```

Repeat in the other direction. Omitting both the directory and
`--capture` creates and verifies temporary studies locally.
