# M3 follow-up review

The [exit review](m3.md#remaining-risks-in-priority-order) identified four
risks. The [measurements](../benchmarks/m3-followup.md) use the M3 exit
revision as the baseline. The changes here apply to the existing research
engine and leave its single-worker and single-decision scope in place.

## 1. Can evidence be swapped between runs?

**The writer now rejects a swap, even at identical IDs and values.**
Previously the writer took a fresh audience, model revision and experiment
ID on every call. A host could put the wrong header on an earlier trial.
The [new session](../../crates/millrace-protocol/src/research/session.rs)
reserves one identity before attempting the operation. Only that instance
can release the result. The borrowed envelope prevents moving the issuer
or overwriting comparison scratch during export. Revocation is permanent.

[Counterexamples](../../crates/millrace/tests/experiments.rs) exchange
envelopes between two hosts with identical numeric scopes, revoke a
previously valid grant, repeat an attempt and request participant access.
The denials leave the sink empty. A sparse failure at row four followed
by an edit and a successful retry still exports the original failing
assignment. The [independent reader](../../crates/millrace/examples/read_research.py)
checks the IDs and both weights separately. Swapping the two weights
would have passed a sum-only check.

The trusted host must authenticate the reader, assign IDs, select readable
fields and protect the low-level producer interfaces. A malicious host
can still fabricate data. The in-process session is a guard against
accidental mixing and stale access. Before network use, tie issuance to
the service's actual authentication and authorisation policy. Previously
written bytes cannot be revoked.

## 2. Does a larger query require a table of every subset?

**Only when the caller asks for a full classification.** A separate
[search](../../crates/millrace-hypotheses/src/sparse.rs) uses a negative
witness to partition the remaining work. Each sibling requires a different
first premise capable of excluding that witness. If no positive case
survives, adding premises cannot help. If no negative case survives,
no strict superset can be minimal. Check every single deletion before
reporting a support. This permits small visit budgets and exact resumption.

[Tests](../../crates/millrace/tests/supports.rs) stop after individual
visits and check that every outstanding minimal support appears in
exactly one pending branch. They compare outcomes and both witness
choices for all masks at 4, 8, 12 and 16 premises, including empty
contexts. A full machine word of candidates works without computing
the size of its power set. One more candidate fails before partitioning.

The dense algorithm remains useful for small queries and complete
exports. The sparse algorithm can require exponential work and repeated
region scans. Its frontier lives in memory. Persisting a frontier across
model revisions would require a new compatibility contract.

## 3. Can the user tell what was established and where?

**The checks distinguish structural absence, cancellation and uncertainty.**
A changed lot size cannot affect the desired adjustment. That still
produces `MR-W001`. In `x - x` the path exists. `MR-W002` records
cancellation, leaves the exported path present and runs both decisions.
Identical operands of strict comparison and identical arms under a
changed guard receive the same treatment. Failure to compute an operand
is still an error. This rule makes no general algebraic independence claim.

An unconditional `A <= B` together with `B < A` now fails at compilation
with both sites. Reversing the second comparison to allow equality
passes. A dynamic guard retains a runtime check. The [location tests](../../crates/millrace/tests/constraints/locations.rs)
compare direct IR, builder uses and parsed CSV occurrences. They also
force machine overflow inside a reflexive comparison and disable the
same computation with a false guard. A stale revision and an offset
inside a UTF-8 character cannot be rendered as valid locations.

The source map is optional, separate from the plan and specific to the
authored snapshot. A CSV adapter exercises the boundary without choosing
a language grammar. Once the textual frontend exists, run the same cases
through its complete parser and binder. Arbitrary coupled systems remain
outside the solver. Undefined arithmetic, unsupported predicates and
exhausted proof budgets cannot become successful deductions.

## 4. Can repeated comparisons and small decisions avoid extra work?

**Warmed comparisons now reuse the full trace storage.** The paired
path shares replay scratch between the two decisions. A borrowed trial
is valid until its last use. Capture only the trials that must outlive
the sweep. The [allocation probe](../../crates/millrace/tests/reference/allocations.rs)
checks against two independent explanations and measures repeated
comparisons. A failed second arm exposes no result. A subsequent valid
comparison using the same scratch still produces the expected first
effect. Changing the branch cannot overwrite an owned copy.

The C7 worker now uses stack views for small inputs and a single output.
A one-row snapshot copies one element directly. Full layout checks,
ordered fault selection, rollback and the bytecode interpreter remain
shared. A separate single-lane interpreter experiment failed to show a
reliable benefit and was discarded. Timings overlap across revisions.
The reduction in setup allocations is reproducible. Admission checks
still cost work per selected row.

## Boundaries retained from M2

The supported contract still requires indivisible principal, adjacent
successors, independent trials and explicit committed cuts. Keep the
[accounting, scheduling and capture checks](m3.md#which-m2-conclusions-survive-m3)
as entry criteria for those extensions. The existing replay, funding,
notice, failed delivery and branch controls remain applicable. This work
adds no general delays, partial repayments, automatic snapshots, native
backend, remote service or parallel execution.
