# Preparing dynamic plans for composition

## M6.5a Stable identities

Names of actors and routes are persistent model keys. Validation hashes their
UTF-8 spellings to typed 64-bit IDs, rejects collisions and stores the mapping
beside dense plan slots. Renaming declares a new identity. A claim, process
or order ticket needs an explicit permanent numeric `key`, unique within
its kind. Accounts retain the provider scope and serial. Never reuse a
retired key. Live replacement and migration are M7 operations.

Driver `scope` (default zero) and `key` identify an independent stream.
They must be unique together across a scenario. The owner slot controls
permission only. Coupled streams retain their explicit common factors.
Generated messages derive their occurrence from the parent occurrence
and revision, stable origin and destination and action `key` (default zero).
Parallel sends to the same destination require distinct keys. Guard
crossings use the process key and crossing count. Trade notices also use
the two ticket keys and fill time. Dense IDs still index histories and
trace sites within the pinned plan. The v2 dynamics digest invalidates
earlier runs. Regenerate checkpoints after updating manifests.

Run `cargo test --locked -p millrace --test processes` to check observation
insertion, actor and route permutation and ambiguous parallel edges.
