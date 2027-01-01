# M2 architecture reassessment

**Verdict. Proceed to M3 for the declared single-worker experiments.**
The strongest guarantee is now atomic accounting. The weakest is the
cost of retaining and explaining many candidate histories. Use the
semantic definitions for derivation, reuse prepared plans across
compatible assignments and materialise evidence selectively. Building
a run tree for all premise subsets would multiply private storage before
the generator has established which decisions matter.

This revisits the [original findings](m2.md) against the [axioms](../design/axioms.md),
[architecture](../design/architecture.md) and [performance rules](../design/performance.md).
Each conclusion applies to the implemented scope. The numbers and
counterexamples below give conditions for reopening it.

## 1. Accounting holds across the crate boundary

**A04, AR06, AR08. Strong.** The previous safe caller could drop a
posting and still publish the debt. The private book and exclusive
[checked postings](../../crates/millrace-accounting/src/ledger.rs)
remove that capability. Cleaning approvals only on error would have
left abandonment exposed. The [tests](../../crates/millrace/tests/funding.rs)
exercise overflow, unrelated subsequent work, retries and branches
taken after abandoned attempts. A fork rebuilds posting scratch, so
an outstanding approval cannot leak into a different run. The ordinary
path keeps a single reconciliation.

The bitmap is sound only for an indivisible, single-use principal.
Before repayment or partial funding, require an amount-bearing position
and exercise partial failure and retry against both sides of the balance
sheet. Extending the meaning of the existing bit would lose information.

## 2. Provenance is enforced for the selected observation

**A02, A06, A08, AR01–AR03. Adequate within one reader and trigger.**
The [negative cases](../../crates/millrace/tests/provenance.rs) are more
discriminating than successful replay. Previously both a forged cash
input and an omitted check could reproduce exactly. Now the declared
source controls gathering and a due observation requires publication.
Equal balances from different accounts still invalidate recovery.
The simultaneous advance cannot retroactively fund the pre-state check.

The host still authenticates readers and supplies exogenous inputs.
A correct number cannot certify that authority. M3 must preserve source,
unit, timing and premise revision through derivation and export. Try
swapping the origin while holding the value constant. Reusing the old
proof or disclosing a hidden input would reopen this finding.

## 3. Explanation supports a controlled comparison

**A09, A10, A12–A14, AR07, P08. Adequate for one intervention.**
At 0.50%, a changed lot cost halves the number of lots with the same
two shares and the same order presence. At 0.40%, presence changes.
A closed venue skips pricing. A changed input alone therefore fails as
a test of the hypothesis. [Decision comparison](../../crates/millrace/tests/reference/comparison.rs)
checks the held-fixed background and distinguishes a changed operation
from a changed observable. [Notice tests](../../crates/millrace/tests/funding/notice.rs)
date privileged issuance at commit five and disclosure at six. Using
the earlier record in a recipient export would violate A06.

A matching latest decision can hide a prior difference. Matching trace
records still leave unused declarations and latent state outside the
comparison. Neither result proves sufficiency or minimal support. M3
must supply the derivation, counterexamples and deletion witnesses and
check that its external reader receives only authorised evidence.

## 4. Scheduling is independent of the supported guard

**A01, A07, AR02, AR06. Good specialisation with a hard timing limit.**
[Guard variants](../../crates/millrace/tests/funding/policy.rs) change
observable cash or notice conditions without changing queue selection.
Validation and planning share the checked successor. This justifies
one pending group because no other instant can intervene. The rejection
of unsupported timing even for a suppressed request is essential.
Allowing a second delay by relaxing validation alone would make the
queue choose the wrong next event.

Keep the bounded representation. Before general delays, require two
overlapping groups, intervening mail, a simultaneous debit, abandonment
and exact restore. Compare an ordered queue with the existing successor
path on dormant and busy plans. Continuous trigger detection would also
need a separate time and failure contract.

## 5. Costs are acceptable for selected experiments

**AR04–AR06, P01–P09. Conditional.** The [ordinary controls](../benchmarks/throughput.md)
justify specialising by schedule shape inside one scheduler. In M2.5b
the permuted million-claim drain fell from about 140–145 ms to 75–76 ms.
The [new controls](../benchmarks/pairs.md#ordinary-controls) still show
sensitivity to cheap refusals. Allocation-free execution alone is too
weak a performance test. Keep refusal and retry separate from successful
drains. Budget simultaneous activity as well as total population. At
100,000 offers the [funding probe](../benchmarks/funding.md) needed
roughly six times the private bytes for simultaneous offers as for serial
ones.

[Paired measurements](../benchmarks/pairs.md) justify reusing an existing
parent. With 100,000 prior fund decisions, one seal plus one live fork
took about 1.0–1.3 ms against 63–73 ms to recover a child from an already
sealed image. The source and seal together hold about 7.2 MB. Borrowing
bounds the lifetime of the extra dependency and avoids a cache of mutable
snapshots. Each child still pays for its full private state. In the wide
empty-history control a copy lost to fresh reconstruction. Always
forking would be a poor default.

Two risks remain. First, every new state field must survive both
independent recovery and live copying. Extend the every-boundary tests
before accepting such a field. Second, saving every successive boundary
still copies a growing journal. Require a measured capture cadence and
retention budget before adding automatic snapshots. The single-worker
controls leave P07 parallel reproducibility and other backends untested.

## Priorities for the end-of-M3 review

1. **Proof reuse and authority.** Expand the lot domain to three shares
   and change a reader or source without changing values. Check that
   stale supports disappear and privileged records stay private.
2. **Search growth.** Report candidates visited, pruned and explained,
   plans prepared and invalidated, peak live runs, bytes and allocation
   traffic. Compare short direct decisions with retained siblings on
   the same selected queries. Check coverage independently of timing.
3. **Runtime regressions.** Rerun the refusal, retry, permuted and wide
   controls and compare first differences with full replay. Reopen any
   measured loss before extending scheduling or adding a new event source.

The [M3 exit review](../contributing/implementation.md#m3-from-assumptions-to-a-generated-hypothesis)
remains a separate assessment of the complete derivation and export path.
