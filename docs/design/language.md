# Millrace as a model-oriented scientific programming language

**Design contract under [AR02](architecture.md#ar02-one-language-many-frontends).**
The [proof of concept](../contributing/implementation.md) implements the Rust API.
The [Edition 1 specification](../language/README.md) defines the grammar
and normative semantic rules. The [syntax guide](syntax.md) explains
placement through a [complete example](syntax.md#a-complete-research-program).
This document sets the architectural and frontend acceptance checks.

A researcher should be able to take a mechanism proposed by the hypothesis
generator, read its assumptions, change one rule in source and rerun the
experiment. The resulting explanation should identify the changed rule
and the first decision it affected.

## Language axiom — a small, composable core

Express a feature with existing declarations, types, contracts and library
functions first. Before adding syntax or privileged semantics, show a concrete
program whose meaning, guarantees or required cost cannot be expressed that
way. Identify what information is missing and where it is still available.
Prefer the smallest general capability that resolves the problem across
domains.

Apply the same test to compiler-known operations. A fast implementation can
specialize an ordinary function while preserving its contracts, diagnostics
and observable behaviour. A missed optimization alone calls for work on the
compiler. A library function that receives a realized value, for example,
cannot reconstruct the random choices that produced it. Pass those choices
explicitly or explain why the operation needs access to the dependency graph.

## What belongs to the language

The [graph](graph.md) defines mechanisms, ports, relationships and state
ownership. [Expressions](expressions.md) define typed calculations.
[Assumptions](assumptions.md) identify premises and their scope.
[Execution semantics](execution.md) govern time, information, random
draws, conflicts and committed effects. These specifications apply to every
program regardless of how it was authored.

| Layer | Responsibility |
| --- | --- |
| Frontend | Retain each authored use and its origin. Text goes through lexing and parsing, binding and semantic lowering. Builders can construct semantic IR directly. |
| Symbols | Represent declarations and structural types, including quantities with no named declaration. |
| Semantic IR | Model IR connects definitions and result uses. Expression IR describes pure computations. Assumption IR records the premises they depend on. |
| Semantic analysis | Validate those representations and store inferred types, conditions, value facts and proofs separately. |
| Execution lowering | Translate a validated selection into typed operations, dependencies, guards and outputs. |
| Plan analysis and optimisation | Check properties of the portable computation. Preserve evidence and validate any proposed change or broader claim. |
| Kernel backend | Prepare and evaluate the plan on a target under the same numerical and failure contract. |
| Runtime | Preserve numerical, ordering and effect rules and trace outcomes back to model identities. |

The [numerical rules](expressions.md#numerical-semantics) belong to the
language. Frontends preserve economic units, numerical domains, explicit
rounding, conversion points and lazy branch selection. Complex
values can have exact rational or approximate real components. Each
operator needs a valid signature for those components. A backend's choice
of register bank or vector width cannot change which programs are legal.

### Naming Millrace declarations

Choose a name that tells the reader what they can do with the declaration.
These are conventions for the standard library, guides and examples. They
do not reserve identifiers or change the grammar of user programs.

| Declaration | Convention | Examples |
| --- | --- | --- |
| Modules | `snake_case` for each path component | `std.finance.pricing` |
| Types, quantities, units, dimensions, spaces, points and enum variants | `PascalCase`. Keep established unit and currency symbols intact. | `ValuationSpec`, `Instant`, `Act360`, `SEK` |
| Models, mechanisms, actors, events, scenarios, experiments, hypotheses, queries, datasets and mappings | `PascalCase` for the declared concept | `Call`, `EuropeanChain`, `NormalLaw` |
| Functions, predicates, methods, constants and value bindings, including instance names | `snake_case` | `normal_cdf`, `open_unit`, `default_limit`, `valuation_specs` |
| Aliases | Follow the target's convention | `Likelihood` for a type, `finance` for a module |

Prefer the domain name when it is sufficient. **Only a `model` declaration
may use the `Model` suffix.** A model can simply be called `Call`. A
record of calibration settings and callbacks is a `ValuationSpec`. A
caller constructs that record with fields and can pass it to a function.
The name should never suggest that the caller can bind inputs or project
outputs from the record as a model instance.

Use a role suffix when it adds information. `Spec` describes configuration
for a computation, `Inputs` its arguments and `Result` its computed
output. In the probability library, `normal` samples, `NormalLaw` maps
a computation and `Normal` holds the interpreted distribution. Keep
compiler primitives such as `real` and `vector` lowercase even when
library types in the same expression use PascalCase.

### Parameter names at the call site

Default to named parameters. Read each call with ordinary variables or
literals and without looking at the declaration. Opt a parameter into
`pos` only when the function name and position make its role obvious.
If two arguments could trade places and still type-check with a different
meaning, give them names. Choose labels that say what the caller supplies.

- Keep familiar unary operations and symmetric pairs concise, such as
  `months(3)`, `sqrt(x)` and `min(a, b)`.
- A clear subject can stay positional while options carry their names,
  as in `lag(rows, offset = 2)` and `filter(rows, keep = eligible)`.
- Name distinct roles even for a short call, as in
  `act_360(start = issued, end = due)`. The same rule applies to helpers,
  lambdas and callbacks such as `update(previous = total, item = amount)`.

This is an API design rule. [F1](../language/functions.md#f1-signatures-and-calls)
defines how the compiler enforces the declared calling convention. Update
callable signatures, implementations and examples together. A caller may
always label a positional parameter when the particular expression needs it.

### One language across frontends

The [frontend plan](frontend.md) uses immutable source and compilation
snapshots. A recursive descent parser requests tokens from its lexer on
demand. A lossless green tree supports lazy red views with source spans.
Binding collects declarations before resolving references in declarative
scopes. The binder constructs semantic IR directly, recording symbols and
revisioned use locations alongside it. Procedural local scopes retain
source order. Keep syntax for editing and recovery in the frontend.
Resolve open type and value relationships through shared analysis.
Memoise requested results with their dependencies and structured
diagnostic bags. Reuse those results across CLI and editor requests.
Localise messages at presentation time.

```mermaid
flowchart TD
    P["Parser and lexer"] --> S["Syntax tree"]
    S --> B["Binding and semantic lowering"]
    B --> Y["Symbols"]
    B --> I["Shared semantic IR"]
    Y --> A
    R["Rust builder"] --> I
    G["Generated model"] --> I
    I --> A["Semantic analysis"]
    A --> V["Validated selection"]
    V --> E["Execution lowering"]
    E --> X["Portable execution IR"]
    X --> D["Plan analysis"]
    X --> K["Kernel backend"]
    A --> F["Value facts"]
```

The [type system](../language/types.md) separates nominal identity from
[structural quantities](../language/quantities.md). Resolve dimensions,
normalised unit products, shape variables and ordered labels in shared
analysis. Carry residual checks and solver evidence into the plan.
Preserve contraction order, transpose semantics and the selected
[minimum-norm solution](../language/solve.md) across backends. Storage
layouts are implementation choices. The M1–M3 currency and instrument
enums describe a limited implementation of the language.

An assumption predicate, an access guard and an order formula use the
same expression vocabulary and typing rules. For instance, dividing
money by a share price can yield a share quantity with no source type
declaration. Symbols can describe that result. The type checker derives
it using currency and instrument identities. See the [two lowering
stages](architecture.md#two-lowering-stages) for the phase boundary.

An analysis may use a [lowered plan](architecture.md#choosing-the-representation-for-an-analysis)
when the plan retains the necessary information. Report the selection,
bindings and conditions that justify the result. A conclusion about the
original program needs independent validation in that semantic scope.

Modules and imports should let authors reuse a mechanism without copying
its equations. Keep the identity and revision of a referenced definition
distinct from its local name and each instance's bindings. The
[module rules](../language/source.md#l2-modules-and-external-names)
define visibility, import conflicts and revision identity. Package tools
must preserve these rules regardless of distribution format.

## Diagnostic outcomes

The proof of concept must demonstrate all four outcomes through the
Rust API and a [runnable experiment](../contributing/implementation.md#m3-diagnostic-acceptance-cases).
Each outcome tells the researcher which action is still valid.

| Outcome | When it applies | What the researcher can do |
| --- | --- | --- |
| Compile-time error | The selected model or experiment violates a known requirement, or a required static guarantee cannot be established. | Inspect the conflict or missing proof. Correct the affected selection before compiling it for execution. |
| Runtime error | A required check depends on supplied data or live state and fails at binding or activation. | Inspect the failing instance and values. Correct the input and retry from the last valid boundary. No dependent effect may be committed. |
| Warning | The specification is legal but there is concrete evidence of a likely mistake. | Inspect the reason and continue with the same model, results and evidence. |
| Open obligation | The available analysis cannot settle a predicate needed for a conclusion. | Inspect the remaining predicate and the reason it is open. Retain independent findings and run valid cases. Withhold the unsupported conclusion. |

These outcomes answer different questions. A warning can accompany a
valid conclusion. An open obligation limits what can be claimed, even
when execution succeeds. If the missing proof is mandatory for execution,
enforce the [required assumption rules](assumptions.md#checking-required-assumptions).
An observed counterexample to a research hypothesis is a result in its
own right.

Give each diagnostic a stable code, outcome, reason and affected use.
Identify the relevant declarations and revisions. Include the expected
condition, available evidence and the consequence for execution or
inference. For dynamic failures, identify the instance and decision
point when available. Respect the reader's access to values and derived
facts. [Diagnostic sites](../../crates/millrace-diagnostics/src/location.rs)
identify the primary occurrence and an optional related site. Map
`Constraint(root, reference)` separately from the premise declaration.
An incompatible bound points to both uses. An undefined requirement
points to its use and the failing expression. Assign each query or
experiment its own source map. Report unmapped sites by ID.

The frontend builds one `SourceMap` from its locations per snapshot.
A [source span](../../crates/millrace-source/src/span.rs) is a half-open
UTF-8 byte range tagged by file and revision. Reject duplicate site
bindings, invalid offsets and lookups against a different revision.
The host supplies stable revision IDs. Source locations stay outside
the plan and the VM. [Parsed fixture rows](../../crates/millrace/tests/constraints/locations.rs)
check the mapping alongside direct IR and builder input. The language
grammar and parser remain separate work.

### Shared diagnostic codes

Use [`Diagnostic::code()`](../../crates/millrace-diagnostics/src/outcome.rs)
and `outcome()` on the typed evidence. `DiagnosticCode::id()` gives
the stable spelling. Neither enum order nor rendered prose identifies
a diagnostic. The same code always has the same consequence.

| Code | Evidence |
| --- | --- |
| `MR-C001` | Other output validation failure in `CompileError` |
| `MR-C002` | Missing, stale or wrong-kind premise |
| `MR-C003` | Invalid guard, Boolean predicate or comparison types |
| `MR-C004` | A mandatory static proof is missing |
| `MR-C005` | An active requirement contradicts fixed values or an admitted domain |
| `MR-C006` | A required computation is known to fail, with expression and arithmetic error |
| `MR-C007` | Jointly impossible bounds with both required uses and the affected operand |
| `MR-C008` | Invalid experiment target, intervention, held assignment, revision or scope |
| `MR-R001` | Kernel batch or layout error in `EvalError` |
| `MR-R002` | Input domain failure for an instance |
| `MR-R003` | Arithmetic failure with instance, root and expression |
| `MR-R004` | A selected instance violates a requirement, with row, output, premise revision and compared values |
| `MR-W001` | No value dependency path from intervention to target in this decision |
| `MR-W002` | A structural path exists but all paths from the intervention to the selected value cancel on successful runs |
| `MR-O001` | Open threshold comparison, with the original step, reason and analysis budget |

`ThresholdDerivation::open_obligations()` borrows the unresolved steps.
Look up their units, background and resolved inputs through the same
derivation. Increasing a budget starts a new query. The original evidence
remains available. The [mandate example](../../crates/millrace/examples/requirements.rs)
uses the same premise for both error outcomes. The [experiment example](../../crates/millrace/examples/experiments.rs)
reports a warning alongside a successful pair.

## Assumption errors

**A provable violation of an applicable, required assumption is a
compile-time error.** Shared semantic analysis checks this before
execution lowering. Rust builders, generated models and the future
textual frontend must agree on which selections are valid.

For example, a scenario fixes the lot size of B at two shares while
requiring `venue.B.one_share`. Reject that scenario. The textual
diagnostic should highlight the conflicting value, point to the
requirement and explain that one share per lot was required and two
were supplied. Preserve the assumption ID, revision, affected use and
scope even without source spans.

The same two-share scenario is valid when a researcher asks whether
the one-share premise holds. Report the failed premise and continue
the analysis. See [checking required assumptions](assumptions.md#checking-required-assumptions)
for the distinction and the rules for runtime inputs.

## Review every model feature now

1. **Can a second frontend express it?** Identify the declarations, typed
   operands, dependencies, guards and permitted effects in semantic IR. Rust
   helpers may construct this data. A closure, a Rust type name or a hidden
   read of host state cannot supply missing economic meaning. External
   primitives follow the versioned operation contract in AR02.
2. **Where is its meaning defined?** Specify evaluation order, units,
   rounding, failures and access rules where relevant. Enforce them on
   every path into execution. A Rust builder must not silently choose an
   economic default that another frontend cannot inspect or vary.
3. **Can a diagnostic find the original use?** Preserve stable definition
   and use identities through lowering and optimisation. Associate textual
   uses with a source revision and span, visual uses with editor elements,
   and generated uses with their derivation and parent references. A model
   with no source file must still produce useful diagnostics by ID.
4. **Can a generator edit it?** Keep independently variable assumptions
   addressable even when their current values agree. A transformation
   should operate on semantic IR and pass through the same checks as a human
   edit. Retain the original definition and record the intervention.

These are design checks for the capability being introduced. The early
Rust milestones can test them using model IDs and typed data alone.

## From a generated hypothesis to editable source

For the [fund example](expressions.md), a generator may predict a purchase
when the return of A crosses a threshold and the venue is open. The
researcher must be able to inspect the target calculation, the lot rule
and the venue guard separately. Emitting only the simplified threshold
would lose the ability to change one of those premises and derive it again.

Emit the model and intervention using the same source constructs available
to a human author. Keep the query, derivation, evidence and run manifest
linked to the program. Preserve references to required data and versioned
external operations. Diagnose unavailable dependencies explicitly.
Reproducing the model's decision establishes a simulation result. Empirical
claims still require the [falsifiability checks](axioms.md#a14-falsifiability).

## Acceptance checks

Apply these as the textual frontend becomes executable. Compare meaning
under the same model dependencies and run contract. Formatting, source
offsets and private execution slots may differ.

| Case | Expected evidence |
| --- | --- |
| Author the M1.1 subtraction in Rust and text | Both resolve target and current B in the same order with the same quantity and result identity. SEK minus EUR fails in both. The textual diagnostic locates both operands. |
| Share one expression across two named results | A diagnostic identifies the failing use and its shared definition. Reformatting source cannot change which economic inputs the result reads. |
| Emit and reparse a generated fund model | Compare bindings, units, guards, assumptions and effect permissions. Reproduce the original decision and its explanation under the declared replay guarantee. |
| Edit the venue guard in source | Closing the venue blocks submission while leaving the desired adjustment intact. The explanation links the changed decision to the edited guard. |
| Require one share per lot and bind two in the same scope | Reject compilation through every frontend. The textual error locates both the binding and the requirement. |
| Supply the lot size at runtime under the same requirement | Where dynamic checking is permitted, accept one and reject two before any dependent effect is committed. |
| Test the one-share premise as a candidate with a two-share binding | Report the failed candidate and keep other supports available. |
