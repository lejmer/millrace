# Millrace language specification · Edition 1

**Normative.** This edition defines the written language and the behaviour a
conforming implementation must preserve. The [delivery plan](../contributing/roadmap.md)
tracks implementation separately. A source file has extension `.mr`. A
compilation selects an edition, a dependency graph and a set of roots.
The CLI can discover sibling modules from file imports or accept explicit libraries.
The [fund program](examples/rebalancing.mr) imports [std.finance](../../stdlib/std/finance.mr).
The [trader program](examples/samplers.mr) imports the Bernoulli, normal and Pareto
[probability modules](../../stdlib/README.md#probability).
The [diffusion example](examples/diffusion.mr) checks the units of a Brownian diffusion term.
The [linear algebra program](examples/algebra.mr) exercises the operator
and solver rules. The EBNF and normative library interface in this
revision supersede earlier drafts of Edition 1.

The [naming guide](../design/language.md#naming-millrace-declarations)
describes the conventions used throughout the library and examples.
The grammar permits other naming styles in user programs.

| Chapter | Rules |
| --- | --- |
| [Lexical EBNF](lexical.ebnf) and [syntax EBNF](syntax.ebnf) | Exact spelling and composition of every source form |
| [Source and binding](source.md) | Tokens, names, scopes, imports, declarations, identities and selection |
| [Type declarations](types.md) | Aliases, nominal records and wrappers, invariants, opaque handles and first-order generics |
| [Dimensions and quantities](quantities.md) | Unit algebra, storage scales and the standard economic vocabulary |
| [Values and evaluation](values.md) | Type formation, literal inference, numerical failures, powers, precedence and built-ins |
| [Native arrays](arrays.md) | Vectors, matrices, labelled axes, transposition, indexing and contraction |
| [Numerical problems](numerics.md) | Method selection, bounds, derivatives, integration, grids and estimation |
| [Linear systems](solve.md) | `A \ B`, rank, singular systems, least squares, minimum norm and numerical acceptance |
| [Functions and contracts](functions.md) | Calls, algorithms, predicates, premises, activation, proof, failure and innovation bindings |
| [Dates and civil periods](calendar.md) | Gregorian arithmetic, weekdays and month boundaries |
| [Empirical inputs](empirical.md) | Datasets, mappings, causal views, research samples, information contracts, estimation, calibration and replay |
| [Models and time](models.md) | Ports, results, composition, state, events, drivers and commits |
| [Simulation experiments](deployments.md) | Annual calendars, account grants, service bindings, measurements and policy arms |
| [Studies and evidence](studies.md) | Scenarios, experiments, quantification, interventions, derivations, supports and hypotheses |
| [Conformance cases and production index](conformance.md) | Required decisions, counterexamples and replay checks |

## S1. Authority

The EBNF determines grammatical acceptance. Numbered rules determine
well-formedness, meaning, failure and evidence. Examples illustrate the
rules. If a guide or an implementation disagrees, this specification
controls Edition 1. Within each chapter the rule for a particular form
takes precedence over a general rule. Later editions must identify
incompatible changes explicitly. A missing compiler capability must be
reported as unsupported. An implementation must never accept it with a
different meaning.

All rules are binding unless explicitly described as examples or
implementation advice. “May” grants a choice only within the stated
observable guarantees. A spelling or implicit operation absent from the
grammar and rules is invalid. The concept of a possible future construct
in a design document grants no syntax. Extensions implemented by a
library use ordinary declared names and pinned signatures. No library
may reinterpret an operator or add syntax. Reserved vocabulary and
predefined operations are defined by L1, T4, V5–V6, A1–A5 and S6–S9.
A module supplies application-specific names through its exports.

## S2. Notation

Both files use the same EBNF dialect. A rule is `name = alternatives ;`.
Juxtaposition is concatenation. `|` separates alternatives, parentheses
group, brackets mean zero or one and braces mean zero or more. Repetition
binds to its contents. Concatenation binds more tightly than choice.
Rule names are lowercase ASCII letters and hyphens. Double-quoted strings
are literal terminals using JSON escape spelling. In the lexical grammar
only, `? [class] ?` matches one Unicode scalar in a character class.
`^` at the start complements the class, `-` between endpoints denotes the
inclusive range, `\xHH` is hexadecimal and `\r`, `\n` and `\\` denote CR,
LF and backslash. Whitespace outside terminals and classes is insignificant
in EBNF. There is no implicit separator inside a lexical rule.

Read `source` over scalars, then `program` over the complete token stream
after [lexical selection](source.md#l1-source-and-token-selection).
The syntax grammar imports `integer`, `decimal`, `string` and `clock` as
whole lexical tokens and `identifier` as the non-reserved subset of `word`.
Quoted syntax terminals match exactly one whole token of that spelling.
The empty string is never an identifier. A valid prefix followed by an
unconsumed token is invalid.

## S3. Judgements and observations

Use Γ for the declarations, types and allowed reads at a use, ρ for
the supplied values, P for established premises and σ for the committed
state. The following judgements define the obligations of an implementation.

| Judgement | Meaning |
| --- | --- |
| `Γ ⊢ e : T` | Expression `e` has the unique type `T` under the formation rules. |
| `Γ, P ⊨ p` | In every admissible case, `p` is defined and true. Establish consistency first. |
| `ρ, σ ⊢ e ⇓ v` | Evaluating `e` on this snapshot yields value `v`. |
| `ρ, σ ⊢ e ⇑ d` | Evaluation fails at the use identified by diagnostic `d`. |
| `σ → σ′` | One successful logical batch commits its complete validated effect set. |

When a rule requires a type, satisfying a condition at run time cannot
repair a type error. An active failed operand propagates its diagnostic.
No value, witness or economic effect can be inferred from that failure.
A successful rewrite must preserve values, failures, permissions, required
evidence and the selected replay guarantee.

The source of a program may equally be a Rust builder, visual editor or
generator. The same declarations, bindings, identities and guarantees give
the same semantics. A textual round trip preserves definitions, individual
uses and their relationships even when file offsets or plan slots change.

### Composition of the rules

Let `Γ ⊢ e ⇐ T` mean that e has a unique type acceptable at destination
T by V2. Let `Γ ⊢ e ⇒ T` synthesize T without a destination. An
unannotated definition uses synthesis. An annotated one checks against
its declared type and stores that type. Use `E(e)` for the outcome of
evaluation in the current environment and snapshot. Write `bind(E, f)`
for f applied to a successful value, propagating a failure unchanged
without entering f. In the following equations a lambda is mathematical
notation. It introduces no source syntax.

| Form | Formation and evaluation |
| --- | --- |
| Name x | Resolve a unique permitted binding of type T under L2–L4. `E(x) = ρ(x)` for a value binding. For a definition demand its initializer under the defining environment, retaining the current use. |
| Strict binary operation | Choose the unique V3 signature `(A,B) → T` after V2. Require `Γ ⊢ a ⇐ A` and `Γ ⊢ b ⇐ B`. Then `E(a op b) = bind(E(a), λx. bind(E(b), λy. op(x,y)))` including V4 failures. |
| Conditional | Require `Γ ⊢ p ⇐ bool` and both branches check against their common T. `E(if p then a else b) = bind(E(p), λv. E(a) if v else E(b))`. The unused branch incurs no dynamic obligation. |
| Short circuit | `a && b` has the meaning of `if a then b else false` with Boolean operands. Disjunction has the meaning of `if a then true else b`. Keep original use locations. |
| Block | Each F2 statement maps a local environment to exactly one of `continue(ρ′)`, `return(v)` or `fail(d)`. Compose with the remaining statements only on continuation. On leaving a scope discard its locals and retain updates to enclosing locals. |
| Contracted use | Compose guard evaluation, F5 entry checks, the subject evaluation and F5 exit checks with `bind`. Return the provisional value only if every required check succeeds. |
| Declarative selection | Close the selected roots over L4 dependencies. Compute the demanded subgraph on the common snapshot using L5. Install proposed changes only by M6. |

These rules apply recursively. In particular a nested call must complete
its own postconditions before its value becomes another operation's input.
An ill-formed subexpression invalidates its enclosing declaration even
when no evaluation rule demands that branch. If no formation rule applies,
reject the form. Distinguish this from exhausting an analysis budget for
a well-formed research question.

## S4. Compilation and execution contract

The manifest pins module revisions, exported definitions, external
operations, data and catalogue vintages. A run additionally fixes the
selection, initial snapshot, observation permissions, clock and horizon,
driver laws and stream assignments, numerical and replay contract, limits
and policy versions used by that selection. Reject missing or incompatible
required entries before dependent work. A static study needs no clock,
driver or ledger when none is reachable.

1. Decode and parse every selected module. Check names, kinds, arities,
   types, scope, access, contracts and dependency structure. Resolve
   independently variable values by identity, including equal-valued ones.
2. Validate the selected roots and their transitive dependencies under
   their bindings. Reject applicable static violations. Carry permitted
   dynamic obligations with their guards. Retain the identity of every
   definition, result, premise, revision and consuming use.
3. Evaluate the requested values or studies. Execution order may vary only
   where observable results are invariant. Retain actual reads separately
   from potential dependencies and sufficient proof premises.
4. Publish complete, authorised results and their evidence. Record the
   resolved manifest, changes and effective times. Reproducing numerical
   results alone does not establish empirical truth.

An implementation can impose finite resource limits. Record them in the
manifest. Exceeding a limit during compilation or execution is a located
failure. Exhausting an optional research search yields partial coverage
or an unresolved conclusion. A limit never authorises truncating an input,
changing a law, dropping a required check or accepting an incomplete proof.

## S5. Outcomes

| Outcome | Consequence |
| --- | --- |
| Compile-time error | Reject the affected selection before execution. Lexical and grammatical failures reject the source unit. |
| Runtime error | Reject the input or logical attempt. Preserve the last committed boundary. |
| Warning | Permit execution and retain the reason for concern. |
| Open obligation | Withhold the unsupported conclusion. Independent conclusions and otherwise valid runs remain available. |

A disproved hypothesis is a research result. A disproved required
condition is an error. A missing mandatory static proof is a compile-time
error even if the condition could be true. Never report an unknown as a
counterexample. Preserve the [diagnostic codes](../design/language.md#shared-diagnostic-codes)
for cases they cover. Include the category, reason, consequence, primary
use and relevant related declarations. Locate source by revision and
half-open UTF-8 byte interval. Include authorised instance, time and values
when available. Use stable IDs for generated or unavailable source.

### Experimental safety across chapters

Apply [A15](../design/axioms.md#a15-experimental-safety) to the entire
dependency chain of each result. A successful compilation admits the
selected computation with its remaining checks. A successful run establishes
the checks exercised on that path. A scientific claim additionally requires
evidence for its stated scope. Neither success transfers an assumption to
another scope or converts a conditional result into an unconditional one.

The [Edition 1 safety requirements](../design/experimental-safety.md) apply
jointly with the chapter rules. For example, disjoint economic windows
under E3 satisfy one condition. Confirmation also requires admissible
preprocessing, label horizons, selection history and statistical evidence.
See [M10.9](../contributing/roadmap.md#m109-experimental-safety) for delivery and
qualification before the interface freeze.

## Checking the documents

Run `python docs/language/check.py` with Python 3.10 or later from the
repository root. This documentation check reads both grammars, checks
references, reachability and production index coverage, recognises the
source examples and the syntax of semantic cases, and rejects
the [malformed fixtures](invalid.txt). It does not execute programs or
decide the semantic cases. It checks the [frontend matrix](../design/frontend-coverage.md)
against the grammars. Run `python docs/language/check_solutions.py` to
verify the exact linear-system answers by independent rational certificates.
Neither command runs a Millrace solver.
