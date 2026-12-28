# M4.1b · Edition 1 coverage

For the subsequent M5 implementation see [dynamic runs](dynamics.md).
The text compiler now binds event handlers, schedules, state, observations,
UniformOpen, checks and transfers. M10.5d connects existing command
ports to [typed institutional routes](institutions.md) through the job. M10.5e binds
[periodic experiments](../language/models.md#m12-periodic-recording)
to committed resource and state paths. [Named selections](economies/selection.md)
cover managed books, positions, loan balances and service measures.
Runtime process and coupling declarations
use the shared run manifest. See the [review](../reviews/m5.md) for the
payload boundary and numerical guarantees.

This inventory maps the revised Edition 1 to the Rust baseline in [Millrace after PR 4](https://github.com/lejmer/millrace/tree/f9821bd2fa45eb1aac3f9bbda73e94f16986cbc3/crates).
Read with the [production index](../language/conformance.md#production-index)
and [frontend plan](frontend.md). The tables retain the original design inventory.
For delivered capabilities see the [M4 implementation log](../implementation.md#m4-implementation-log)
and [architecture review](../reviews/m4.md). The compiler parses all
productions. Its executable paths cover the fund, static studies, exact
and approximate procedures, records, native arrays and linear solves.
Mechanism scheduling and stochastic execution belong to M5.

## Reading the matrix

- **Text** stays in the source, syntax and editor layers. Preserve each
  occurrence with a revision and half-open byte span, including recovery.
- **Direct** has a representation today for the indicated subset.
- **Desugar** translates to other forms while preserving identity, order,
  laziness, faults and evidence. Its target may itself require implementation.
- **Extend** needs new shared declarations, operations or analysis.
- **Runtime** depends on a later execution capability. Diagnose a valid
  unsupported selection at its use until that capability ships.

Each production appears once in the first column. Different alternatives
within it can have different destinations. Milestones indicate delivery
of the listed behaviour. All text starts in `millrace-parser` and
`millrace-syntax`. The binder records distinct definition and occurrence
IDs, including implicit operations, before shared checking. Keep each
diagnostic tied to the consuming use and its related declarations.
Names in the tables omit the `millrace-` crate prefix.

The [owner list](architecture.md#ar08-rust-workspace-boundaries) applies
throughout. For value operations, extend expression IR, type checking and
the reference evaluator together. For executable operations also check
execution IR, lowering, bytecode emission, verification and VM support.
A `Custom` expression with an operation ID and version does not supply
an executable call instruction. For analytical requests, validate the
selection through the same shared passes, then route evidence to symbolic
analysis, hypotheses or experiments outside the kernel.

## Source and declarations

| Productions | Route and dependencies | Identity and failure | Delivery |
| --- | --- | --- | --- |
| `source`, `spacing`, `space`, `tab`, `line-end` | Text. Source validates UTF-8 and indexes lines. Parser preserves exact endings. | File revision and byte offset. Reject invalid encoding and lone CR. | M4.2a/e |
| `trivia`, `comment`, `comment-char` | Text. Attach comments and whitespace to lossless tokens, including EOF. | Trivia occurrence and width. A comment consumes no following line. | M4.2d–h |
| `token`, `word`, `letter`, `symbol` | Text. Lexer takes longest matches. Parser resolves contextual words. | Token occurrence. Locate invalid characters, reserved-name misuse and recovery insertions. | M4.2d–f |
| `digit`, `digits`, `integer`, `decimal` | Text then extend. Bind exact magnitude and context through symbols and numerics. | Literal use, expected unit and domain. Diagnose separators, ambiguity and range. | M4.2e, M4.4–5 |
| `string`, `string-char`, `escape` | Text then desugar. Decode for premise metadata, retaining original spelling. | Attribute argument use. Reject bad escape or unterminated string. | M4.2e, M4.7 |
| `clock` | Text then runtime. Parse HH:MM and resolve through the calendar. | Schedule occurrence. Reject invalid hour or minute and unresolved clock mapping. | M4.2e, M5.2 |
| `program`, `declaration` | Extend. Binder collects module interfaces and exports before bodies. Symbols own named interfaces. | Module revision and declaration ID. Reject duplicate declarations and private type leakage. | M4.3 |
| `path`, `import` | Extend. Bind module dependencies and qualified names. Study imports instead resolve scenarios. | Segment use and resolved target. Diagnose cycles, ambiguity, inaccessible and missing names. | M4.3, M4.8 |
| `module-import`, `selection`, `alias` | Extend binder and public interfaces to handle re-exports, qualification, transparent aliases and selected members. | Preserve original IDs across paths. Reject conflicting exports, hidden names and alias cycles. | M4.3 |
| `lambda` | Specialise the signature in the enclosing type environment. | Check contracts and returns in an independent scope. Reject captures. | M10.6a |
| `method` | Resolve a method in its nominal owner scope. | Check receiver, static context, defaults and return invariants. | M10.6a |
| `enumeration`, `match`, `case` | Nominal enum values and ordered guards. | Reject unreachable cases, incompatible identities and incomplete coverage. | M10.6a |
| `type`, `nominal`, `invariants`, `opaque` | Direct for Boolean and exact scalar quantities. Extend symbols, constructors, invariant uses and provider validation. | Nominal declaration, field, constructor and use IDs. Reject layout cycles, failed invariants and forged handles. | M4.3–7, M6.1 |
| `generic`, `generics`, `type-arg`, `type-args` | Extend symbols and binder with type, numeric, unit and integer parameters. Check instantiated uses in shared analysis. | Parameter, normalised substitution and use IDs. Reject kind, shape and inference conflicts or expanding recursion. | M4.3–6 |
| `dimension`, `measure`, `quantity`, `unit-product`, `unit-factor`, `unit-power` | Extend the fixed SEK/EUR and instrument subset to canonical unit maps, scaled literals and library quantities. | Dimension, unit, quantity and exponent uses. Reject mixed identities, invalid ratios at boundaries and scale overflow. | M4.3–5 |
| `text-constant`, `text-reference` | Resolve imported names, fold and intern immutable text. | Cycles, escapes, wrong kinds and metadata. | M10.6a |
| `dataset`, `data-role`, `mapping`, `column-map`, `data-source` | Resolve typed schema roles, mappings and data bindings. | Reject invalid role types, duplicate columns and dynamic names. | M10.6a |
| `research-sample`, `partition` | Resolve half-open windows and sample obligations. | Repeated roles, restricted lookups and overlap errors. | M10.6f |
| `point` | Resolve nominal origins and displacement types. | Reject incompatible origins, point scaling and vector ordering. | M10.6a |
| `coordinate-space` | Check nominal extents, ordered labels and unit patterns. | Carry axis identities to inputs and outputs. Reject repeated labels, reorderings and incompatible term types. | M4.5b |
| `constant` | Extend. Shared constant evaluation checks dependencies and budgets. Desugar successful values into typed constants with origin. | Constant declaration and each reference. Reject cycles, runtime dependencies and demanded faults. | M4.4–6 |

## Values, calls and obligations

| Productions | Route and dependencies | Identity and failure | Delivery |
| --- | --- | --- | --- |
| `expression` | Direct for the supported lazy `If`. Type checker validates both arms. Lowering emits `Branch`. | Guard use and each arm. Reject non-Boolean guards or incompatible values. Fault only on the demanded path. | M4.4 |
| `disjunction`, `conjunction` | Desugar to lazy Boolean conditionals after adding Boolean constants. | Preserve operator and operand occurrences, short-circuit paths and first fault. | M4.4 |
| `comparison` | Direct for value `>` and restricted constraint comparisons. Extend value operations to other relations. | Comparison use and ordered operands. Reject mixed units, chained comparisons and complex ordering. | M4.4–5 |
| `sum`, `product` | Direct for supported exact scalars. Extend evaluation, plan and backend for pointwise operations, `@` and `\`. | Operator, component, reduction and RHS column uses. Preserve fault order and rank evidence. Reject incompatible axes and uncertified results. | M4.3–5c |
| `power` | Extend scalar and element-wise exponentiation with V6 grouping and Q3 unit constraints. | Base, exponent and operator uses. Reject dynamic unit powers and demanded zero reciprocals. | M4.5a–b |
| `unary` | Extend for signed literals and negation. Desugar Boolean negation to a conditional. | Sign use and literal range. Preserve minimum signed integer and real signed zero. | M4.4–5 |
| `postfix` | Extend for projections, specialisation, transpose, indexing and calls. Binder resolves members, checker verifies permissions and signatures. | Each field, index and invocation. Reject forbidden reads, wrong receivers and invalid indices. | M4.3–6, M5.1 |
| `primary` | Direct for input and expression references, typed zero and one. Desugar grouping. Extend general literals, `result`, arm names, sequence and array literals. | Track reference, result owner, arm and element index. Reject unavailable names and ambiguous empty sequences. | M4.3–8 |
| `expressions`, `arguments`, `argument` | Desugar lists to ordered uses. Direct for supported `max` and `floor`. Extend calls and remaining built-ins. | Track written order and destination slot separately. Reject duplicate, missing and unknown labels and invalid domains. | M4.4–6 |
| `signature-list`, `signature-item`, `parameters`, `parameter` | Extend symbols with ordered callable signatures. Bind defaults in the preceding parameter scope. | Signature and parameter IDs. Reject incompatible callable types, invalid positional groups and forward defaults. | M4.5–6 |
| `innovations`, `innovation` | Bind distinct formal parameters to primitive inputs. Reuse typed calls and contracts. | Parameter, component and call sites. Reject invalid support, type mismatch and explicit overrides. | M10.5b3 |
| `function`, `predicate` | Extend expression IR with callable definitions and invocation. Desugar a predicate to a named Boolean callable while preserving its kind. | Function, call and result IDs. Reject impure capture, invalid returns and unverified indirect obligations. | M4.5–7 |
| `block`, `statement`, `local`, `assignment`, `assign-op` | Extend expression IR with ordered blocks and local slots. Control-flow analysis checks paths. Desugar compound assignment with one previous read. | Block, local, write and return uses. Reject shadowing, immutable writes and unreachable statements. | M4.6 |
| `branch`, `loop`, `range-op` | Extend control flow, lowering and VM with branch, iteration and return edges. Study intervals use the same endpoint spelling. | Condition, bounds and iterator uses. Check return coverage and resource exhaustion. Never increment past maximum. | M4.6, M4.8 |
| `premise`, `metadata`, `category` | Direct for revisioned binding and constraint catalogue entries and five named categories. Extend for general premises and typed metadata validation. | Premise ID, revision and consuming use. Reject stale references, repeated keys and invalid provenance. | M4.7, M8.1 |
| `contracts`, `obligation`, `guarded` | Direct for supported guarded, required and static result constraints. Extend to all subjects, individual repeated uses, exit checks and entry guard capture. | Subject, use, guard and phase. Distinguish inactive, refuted, missing static proof and dynamic failure. | M4.7–8, M5.1 |

## Models, studies and effects

| Productions | Route and dependencies | Identity and failure | Delivery |
| --- | --- | --- | --- |
| `model`, `member`, `instance` | Bind nested model uses to private scopes and shared computation entries. Resolve replacement interfaces once per selected variant. | Model, instance and link IDs. Reject containment cycles and duplicate producers. | M4.3, M4.8, M5.1 |
| `port` | Direct for fixed or column inputs, access flags and limited observation sources. Extend roles and replaceable defaults. Runtime for general routed delivery. | Port, provider, reader and revision. Diagnose missing, conflicting, stale and unauthorised reads. | M4.3–4, M5.1 |
| `definition`, `output` | Direct for expression definitions and roots. Desugar shorthand to a distinct result referencing its definition. Extend aliases and occurrence mappings. | Expression and root IDs remain distinct. Diagnose cycles, missing definitions and mismatched exposures. | M4.3–4 |
| `scenario`, `background`, `binding` | Extend model IR for reusable scopes. Resolve each inclusion and binding to one effective producer. Direct for the resulting fixed input subset. | Inclusion, instance and binding use. Reject cyclic inheritance, duplicate bindings and outcome-dependent values. | M4.8 |
| `study`, `study-item`, `expt-item` | Extend model IR with request, filter, candidate, target and expectation roles. Direct for a candidate constraint on a root. | Study, case, role and selected result. Reject invalid cardinalities. Keep empty populations distinct from refutations. | M4.8, M8.2 |
| `domain` | Direct for specialised finite partitions. Extend hypotheses with typed sets, intervals and general domains. | Port and endpoint uses. Reject duplicate elements. Preserve openness, empty ranges and coverage limits. | M4.8, M8.2 |
| `intervention`, `arm` | Direct for a validated single change on one decision. Extend experiments to joint changes. Runtime for coupled trajectories. | Intervention, arm, held inputs and observation rights. Reject conflicting holds or a failed comparison. | M4.8, M5.6, M8.4 |
| `request` | Direct for restricted traces, threshold derivation and support search. Extend typed recording, explanations, proofs and counterexample search. | Request, target, premise set and witness. Report unsupported operations and exhausted budgets separately. | M4.8, M8.2–4 |
| `event`, `field` | Extend ordinary record fields in M4. Direct for fixed claim and money payloads. Runtime for general event records and routes. | Event type, field and delivery IDs. Reject duplicate fields, malformed payloads and mismatched routes. | M4.3–5, M5.1 |
| `body`, `action` | Model IR. Handler-local definitions, contracts and guarded demands. | Check nominal events, scope, lazy effects and rollback. | M10.5a2 |
| `coupling` | Bind an independent site or a shared group at creation or per occurrence. | Enforce compatible component layouts and shared occasions. | M10.5a3–b3 |
| `actor-type`, `actor-item`, `template` | Model IR. Bind named owners, resources, role arguments and endpoints. | Check creation demands, provider grants, nominal payload and owner authority. | M10.5a1 |
| `state`, `mechanism`, `mechanism-item` | Runtime. Model IR records owner, initializer, trigger and effects. Runtime activates against a snapshot. | Owner, state and activation IDs. Reject unauthorised writes, illegal trigger reads and duplicate transitions. | M5.1–2 |
| `duration` | Desugar exact units to a canonical duration. Direct for fixed seconds and batch indices. Runtime for recurring schedules. | Occurrence and delivery instants. Reject overflow and unsupported clock conversions. | M5.1–2 |
| `driver` | Runtime. Symbols describe versioned laws. Stochastic services supply draws to the runtime. | Law, instance, coupling and activation key. Reject incomplete dependence declarations or invalid support. | M5.4–6 |
| `effect`, `posting` | Direct for limited scheduled checks and settlement plans. Runtime for general `next`, `check` and `transfer` with accounting validation. | Proposal, posting, account and commit IDs. Distinguish refusal from invalid amounts, conflicts and unbalanced publication. | M5.1–2, M6.1–4 |

## End-to-end checks

1. **Subtraction.** Bind the [adjustment](language.md#acceptance-checks)
   inputs and both operand uses. [Model IR](../../crates/millrace-model-ir/src/model.rs)
   maps a result to an expression. The type checker validates matching
   currency. Lower `Subtract` to a [plan step](../../crates/millrace-execution-ir/src/plan.rs),
   emit and verify bytecode, then run the VM. Compare SEK 48 and −5 with
   [Rust](../../crates/millrace/examples/subtraction.rs). Reject EUR at the
   original incompatible uses before lowering.
2. **Guarded order.** Resolve `buy_lots` in the [fund](../language/examples/rebalancing.mr).
   [Expression IR](../../crates/millrace-expression-ir/src/expression.rs)
   contains both paths. Dependency analysis checks all reads. The plan
   preserves the guard and the VM evaluates only the selected branch.
   A closed venue gives zero with no division, while a bad supplied
   price still fails input validation.
3. **Algorithm.** Bind [capped_sum](../language/examples/algorithms.mr)
   to a signature, mutable local, loop, indirect call and early return.
   Check call contracts and return paths. M4.6 needs verified control
   flow and iteration in the plan and backend. The existing expression
   DAG cannot execute it. Verify the cap of 12 and a failing depth limit.
4. **Requirement.** Resolve `NoLeverage` through the [constraint use](../../crates/millrace-assumption-ir/src/constraint.rs).
   The solver rejects a fixed 130% portfolio with `MR-C005`. A deferred
   check reaches the plan and actual input row. Expect `MR-R004` before
   any publication, as in [requirements](../../crates/millrace/examples/requirements.rs).
5. **Experiment.** Resolve the shared background, arm assignments and
   records for `LotSizeEffect`. The [experiment validator](../../crates/millrace-experiments/src/design.rs)
   checks held values and access. Run both arms of the same decision,
   record SEK 48 twice and compare one lot with zero. Preserve `MR-W001`
   on the unaffected adjustment. Never infer a comparison from a failed arm.
6. **Event.** Bind [Payment](../language/examples/events.mr), its trigger,
   fields and posting labels. Today's [payloads](../../crates/millrace-symbols/src/event.rs)
   cannot represent that record. M5 adds delivery and activation. M6
   validates account effects and commits accepted debits and credits
   together. Replay a refused transfer and verify no posting. A same-batch
   observer must see opening balances.

7. **Portfolio.** Bind [holdings](../language/examples/portfolio.mr)
   through re-exports. Expand the two indexed unit pairs. Check labelled
   axes before contracting to SEK 80. Reversing one axis rejects the
   program even with matching lengths.
8. **Linear system.** Specialise [fit](../language/examples/algebra.mr)
   at two rows and two columns. Preserve the solve operation, units,
   rank policy and failure site through the plan. Verify the minimum-norm
   fit and residual using the [oracles](../language/conformance.md#linear-system-oracles).
   Ordinary scalar division and matrix inversion cannot implement
   this operation for singular or rectangular inputs.

Use the [conformance cases](../language/conformance.md) as independent
oracles. M4.1c specifies concrete interfaces and measures representations.
M4.1d turns the rows into parser, recovery and semantic fixtures. A row
moves from design to implemented status only with the corresponding
[delivery evidence](../roadmap.md#how-to-ship-a-step).

## Reproducing the inventory check

Run `python docs/language/check.py` from the repository root. It compares
the matrix and production index against both grammars and rejects missing,
duplicate or unknown entries. This compares names only. The traces above
specify the expected compiler and runtime behaviour. Run
`python docs/language/check_solutions.py` for the exact solve certificates.

Run `python -B docs/language/mutations.py` to verify a positive and
negative lexical case per rule and regenerate the syntax mutation index
in memory. Use `--write` after an intentional grammar or fixture change.
`cargo test --release -p millrace-parser` applies those edits and compares
the recovered tree and diagnostics against a cold parse in both directions.
