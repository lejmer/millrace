# Point-in-time price replay

[Call](payoff.mr) computes the intrinsic value per share at expiry. The
[study host](../../crates/millrace-frontend/tests/observations.rs) supplies
a strike of SEK 100 and a single North quote for tick 10. Run from the
repository root.

```sh
cargo test --locked -p millrace-frontend --test observations
cargo test --locked -p millrace-data
```

| Decision | Eligible price | Intrinsic value |
| --- | --- | --- |
| Tick 10 | Missing | No activation |
| Tick 12, batch 0 | 104.50 | 4.50 |
| Tick 12, batch 1 | 101.00 | 1.00 |
| Replay tick 12, batch 0 | 104.50 | 4.50 |

The host supplies the dataset and observer policy through Rust. The model
contains neither. The host checks an exact economic key at each decision.
Revising an observation changes its revision number while preserving its
entity, economic tick and sequence. A new trade at the same tick needs a
distinct sequence. A later receipt can delay visibility beyond publication.
An unavailable required quote stops evaluation. A null price also stops
evaluation and has a separate failure.

The in-memory provider takes ordered keys, ascending revisions per key,
and aligned integer, fixed decimal or boolean columns. The caller supplies
an immutable access policy and a digest covering source and policy details.
Changing a projection, its type, any value or the supplied digest invalidates
the snapshot fingerprint. Retain the fingerprint outside the model for
replay. A view can narrow its knowledge boundary and query a different
economic time, including the time of an already announced future event.
