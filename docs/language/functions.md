# Functions, predicates and contracts

[Edition 1](README.md) · [Types](values.md) · [Contract outcomes](README.md#s5-outcomes)

## F1. Signatures and calls

`func` declares a pure function. Resolve generic parameters by
[T4](types.md#t4-generics). `predicate` declares a pure Boolean function
with an expression body. A predicate call has no enforcement effect by
itself. Expression and block bodies have identical call, contract and
failure behaviour. Check the expression or each return against the
declared result. Return types never select an overload.

1. Parameter names are unique. Only an initial contiguous group may use
   `pos`. All other arguments must be named. A default is an expression
   of the parameter type over constants and preceding parameters. Reject
   forward, cyclic and self references in defaults. In a callable type
   spell names, types and positional flags only.
2. Resolve the callee before its arguments. Positional arguments precede
   named arguments and fill the corresponding leading slots. Named
   arguments may also address positional slots. Reject missing required,
   unknown, excessive or multiply supplied arguments. There is no implicit
   receiver or conversion between parameter names.
3. Evaluate supplied arguments exactly once in written order. Evaluate
   omitted defaults in parameter order, referring to the bound values.
   No argument substitution may duplicate a failure or skip a demanded
   operation. Check applicable preconditions before entering the body.
4. Bind parameter values immutably in a fresh activation. Evaluate a single
   expression or run the block to its first executed return. Check applicable
   postconditions against that value. Return it only on success.
5. A named function or predicate may be passed as a value of matching
   callable type. Match arity, names, positional flags and types exactly.
   An indirect call requires all arguments. Retain the actual callable's
   identity, contract and permissions. Calling through a parameter cannot
   circumvent a static requirement. Account for all possible callees or
   reject where a required guarantee cannot be established.

Evaluation may read arguments, constants and local values. External pure
operations obey [L2](source.md#l2-modules-and-external-names). Functions
cannot capture model inputs or mutable state, read clocks, perform I/O,
draw randomness, schedule work or publish effects. Pass permitted values
explicitly. A sequence argument is an immutable value. An implementation
may share its storage without making mutation observable.

### Anonymous functions

A `lambda` is an expression with a callable signature, explicit result,
optional contracts and a block. Its parameters have no defaults. The
body has its own return boundary. Creation does not run the body or
check its preconditions. Indirect calls follow the ordinary call rules.

Resolve names in a fresh value scope rooted at the declaration module.
Enclosing type parameters remain in scope. Enclosing arguments, locals,
model ports, the receiver and the surrounding postcondition's `result`
are unavailable. Supply varying inputs as arguments. A callable needs
only a routine identity and carries no captured values.

### Methods

In a record body, declare an instance `func` or a `static func`.
Fields and methods share a namespace. A method sees the enclosing
generic parameters. `Self` names the closed type, including those
arguments. Method type parameters must use distinct names. Resolve
the method in its declaration module even when called via an alias.

Evaluate the receiver of `value.method(...)` exactly once before
ordinary arguments. Bind the read-only local `self` throughout the
method, including defaults and preconditions and postconditions.
A static call such as `Interval<int>.singleton(1)` has no receiver.
Reject a receiver on a static call, a missing receiver on an instance
call or an explicit parameter named `self`. Methods use ordinary
positional and named arguments, generic specialisation, purity rules,
work budgets and postconditions. They do not introduce dynamic dispatch.
See [declarations](examples/declarations.mr).

## F2. Procedural bodies

A block executes statements in source order. Each nested block has a new
lexical scope. Bind a local only after evaluating its initializer. Infer
the type unless annotated. Local types never change. An assignment may
target only a visible `let mut` name in this activation. For `x += e`,
`x -= e`, `x *= e`, `x /= e`, `x @= e`, `x \= e` and `x ^= e`,
read the previous value once, evaluate
`e` once and apply the corresponding binary operator. Apply the same
assignment compatibility as `x = e`, including invariants and shape.
`A \= B` means `A = A \ B`. Use `A = A';` for transpose assignment.
Failure stores nothing.

An `if` statement requires a Boolean condition. Execute the chosen block
or the next `else if`. A missing `else` performs no work on false. A
`return` leaves the entire function, including enclosing loops. A body
must return on all syntactic paths. A return guarantees exit, as does a
conditional whose two arms both guarantee exit. A loop alone never
guarantees exit. Reject statements following a guaranteed exit.

`for item in xs` evaluates a sequence or homogeneous vector once and visits its elements in
ascending index order. `for i in lo..hi` and `for i in lo..=hi` evaluate
the two dimensionless integer bounds once, left to right. Visit ascending
integers with an excluded or included upper endpoint respectively. A
descending interval is empty. Termination at the maximum integer must
not compute its successor. Each iteration binds a fresh immutable name
and starts a fresh body scope. A failed operation interrupts the call.

A value of the canonical `std.iteration.Iterator<S, T>` is also a
traversal source. Evaluate the source once and initialise a private
cursor with its `initial` value. Call `next` with that state. An absent
step ends the traversal. Otherwise replace the cursor with the returned
`state`, bind the immutable `item` and execute the body. An absent item
inside a present step is still an item. Repeat only on normal body exit.
Count the final call, each successful call and each entered iteration.
An early return, yield out of the loop or failure must not demand the
next step. Work exhaustion fails the enclosing operation. An iterator
with the same field names from another module has no such privilege.

The [iteration module](../../stdlib/std/iteration.mr) also provides
`items` for sequences and `scan(source, initial = seed, apply = step)`.
The callback takes named `previous` and `item` arguments. Its `Transition` replaces
the accumulator and supplies an ordered sequence of emissions. Drain
these before reading the next input. An empty emission continues scanning.
An exhausted source causes no implicit flush. Each scan traversal starts
at the original state. The [observation example](../../examples/empirical/renko.mr)
carries economic time, publication and source identity explicitly.

Recursion, including indirect recursion, is permitted in function bodies.
A caller may explicitly specify a positive maximum call depth or work
allowance per root evaluation. By default execution proceeds without
an imposed quota. Count entry to each source callable, including
predicates, and each entered loop iteration as one unit. Include calls in
contracts and defaults. Count the outermost call at depth one. Diagnose
an exhausted budget before the next entry. Shared definitions are demanded
once per root and activation. Retain logical charges when inlining, caching
or sharing across roots. Resource failure never counts as a return or a
negative test result. Constant evaluation uses the same rules with the
compilation budget. Recursive expansion of a contract needed to admit its
own call is a circular proof and is forbidden.

### Block expressions

Use `{ statements }` anywhere an expression is allowed. A statement
block following a function signature, condition or loop header remains
a statement block. A block expression creates a new local scope and
inherits the surrounding purity and information restrictions.

`yield e;` evaluates e once and exits the nearest enclosing block
expression, including intervening loops and statement blocks. Reject a
yield outside such a boundary. Use the expected type if available.
Otherwise infer the type from the first yield in source order. Each
other yield must be assignable to that type. All paths must terminate
by yield or by an allowed return. Apply the same syntactic exit rules
as for a function body. Reject a block with neither a yield nor an
expected type.

`return` inside a block expression in a function body exits the
function and runs its postconditions. A default, contract or constant
cannot return from a function. Evaluate operands left to right and
retain the value of an earlier operand if a later block reassigns its
source local.

### Matching

Evaluate the subject of `match` once. For a Boolean or closed enum
subject, try cases in source order. A case names a value of that
type or the wildcard `_`. Evaluate a Boolean `when` guard only after
a successful pattern. A failed guard continues with the next case.
Execute only the first selected block expression and use its yielded
value as the result. Apply the block expression typing rules across
all arms.

A bare identifier binds the subject for the guard and arm. In a
nullable match, `none` covers absence, `?p` matches the payload of a
present value against p, and an unprefixed binding or wildcard covers
both states. No arm-local name escapes its case.

Require exhaustive coverage. A guarded case contributes coverage only
when its guard is statically true. A literal false guard, a pattern
already covered by earlier unconditional cases or any case after
complete coverage is an error.

## F3. Premise declarations

A premise is a named Boolean expression with a revision and a category.
The optional modifiers `initial`, `behavioural`, `scenario`, `institutional`
and `observation` identify provenance. An unmodified premise is general.
The category supplies no truth value, priority or enforcement. The same
declaration may govern independent uses. The effective catalogue also
contains economic choices supplied as bindings, policy rules and input
data. Changing the value, meaning, scope or provenance of a declaration
requires a new revision. Distinct instance values of an unchanged column
do not by themselves revise its declaration.

A premise accepts these metadata keys once each.

| Form | Meaning |
| --- | --- |
| `@revision(2)` | Positive unsigned 32-bit revision. Default 1 for a new identity. |
| `@origin("Fund mandate")` | Nonempty provenance label. Default to the declaration's source identity. |
| `@rationale("No borrowed exposure")` | Nonempty explanation. Absence means no rationale supplied. |

Reject unknown keys, duplicate metadata, wrong literal kinds and revision
reuse with changed meaning. Pin effective references, including the
applicable time, instance, origin and guard. A reference to a stale or
ambiguous revision is an error. Reordering declarations cannot resolve
a conflict. Preserve a diagnostic link to the declaration and to each use.

## F4. Contract subjects and placement

The signature identifies the entity. Write all obligations together after
the signature, before the `=` that introduces a definition or representation,
the opening brace of a body, or the terminating `;` of a declaration
without a body. For functions with innovation bindings, F6 places
`uses` between the signature and the obligations. Study bindings,
interventions, filters, expectations and evidence requests belong to the body.
A declaration's obligations are inherited by each use in its scope.

| Subject | Preconditions | Postconditions and `result` |
| --- | --- | --- |
| `func` | Parameters and constants | Same environment and the returned value |
| `def` | Values in scope before evaluating the definition | Same environment and the computed value as `result` |
| `out` | Declaring instance's available values and premises | Same snapshot and this result use's value |
| `model` | For every selected activation, on its input snapshot | For each successful selection, over the simultaneous model values. No implicit `result`. |
| `mechanism` | Trigger, inputs and permitted pre-state | Proposed successful post-state and readable outputs before publication. No implicit `result`. |
| `scenario`, `expt`, `query`, `hyp` | Each instantiated case in scope | Over completed case values. No implicit `result` and no dependence on the requested conclusion. |

Write clauses between a definition's optional type and its equals sign.
Check them when the definition is demanded. A separate `out` declaration
can add obligations. Both sets apply, with each guard sampled once before
the computation. A definition cannot depend on itself through a clause.

T2 additionally allows construction invariants on distinct types,
records and quantities. Other declaration forms reject clauses. In a subject without
a unique result, refer to named values. A precondition cannot depend on
an output whose evaluation it licenses. A postcondition referencing an
additional value adds that dependency. Reject a circular demand. A
postcondition cannot expand a reader's permissions.

`requires(p, q)` demands both Boolean conditions. `ensures(p, q)` guarantees
both on successful completion. Each condition has its own identity.
Repeated clauses are conjunctive. `when(g) { ... }` samples a Boolean
guard in the precondition environment on entry. If false, omit the
enclosed obligations. If true, check them at their respective phases.
Guards cannot refer to `result`. Multiple clauses never imply a sequence
of state updates.

## F5. Discharge and enforcement

For an active use with background P, guard g and condition p, establish
the definedness of the guard and then the obligation `g ⇒ p`. Use only
independently established evidence, including validated input domains.
For postconditions extend the background by checked preconditions and
the successfully computed body. Never use `p` as evidence for itself.
Require a consistent background before publishing any entailment.

| Evidence | Required action |
| --- | --- |
| Guard provably false | Keep the use as inapplicable. Do not demand its predicate. |
| Truth and definedness proved wherever applicable | Retain supporting assumptions and guards. The runtime check can be omitted. |
| A known active violation, unavoidable undefined check or inconsistent active requirements | Reject compilation of the affected selection. Include the conflicting evidence. |
| Truth or applicability still depends on runtime values | Preserve an executable guarded check. Reject compilation if that check cannot be enforced. |
| Unproved `static requires` | Reject compilation even if a runtime check would be possible. Report a missing proof separately from a refutation. |

At minimum perform evaluation of fixed demanded expressions, Boolean
guard simplification, input domain checks, identical-operand comparisons
on defined values, and consistency of unconditional equality and ordered
bounds on a shared operand or ordered pair. Track strict endpoints and
reversed comparisons without introducing unchecked subtraction. More
powerful deductions must carry verifiable evidence. Record the proof
profile and resource limits in the manifest. An unresolved optional proof
never licenses required execution.

A possible bad runtime input alone does not disprove an admission
condition. An explicit guarantee over all admitted inputs is refuted
by one admissible witness. A dynamic precondition failure blocks the
dependent work. A dynamic postcondition failure discards the provisional
result and prevents dependent publication. A failed check is a diagnostic,
even inside a study searching for counterexamples.

## F6. Innovation bindings

A `func` may specify how a `sample` site supplies some of its parameters.
Place one nonempty `uses` clause after the result type and before contracts.

```mr
module trials;

using std.random;

func trial(p: real, u: real) -> bool
    uses(u = UniformOpen(0.0, 1.0))
    requires(probability(p), open_unit(u))
    = u < p;
```

An ordinary call such as `trial(p = 0.75, u = 0.42)` evaluates to true.
It consumes no randomness. The clause leaves the callable type, purity,
contracts and ordinary argument rules unchanged. A predicate can check
the support of a value. A predicate cannot select a probability law.

1. Bind each left side to a distinct formal parameter without a default.
   Check declarations even without a sample site. Check type-dependent
   constraints at instantiation. The right side must be a primitive below.
   Accept positional or named bounds in F1 order, exactly once each.
   Use numeric literals with an optional leading minus. Each `UniformInt`
   bound can also name an ordinary dimensionless `int` parameter of the
   function. Supply it explicitly or use a default that precedes the
   innovation in parameter order. Evaluate the argument once. Reject bounds
   referring to innovations, invalid types, reversed intervals and nonfinite
   values. Bindings cannot depend on their order or recursively sample.
2. In `sample success: bool = trial(p = 0.75) independent;`, resolve the
   path by the usual module and visibility rules. A resolved symbol must
   name a function with a clause. An unresolved name is an error.
   Remove generated parameters before matching positional and named
   arguments and inferring generics. Require the instantiated result to
   match the declared sample type. Reject explicit overrides of generated
   inputs. Evaluate defaults in the complete parameter environment per F1.
3. At each active site supply one primitive value per named component
   using [M9 and M10](models.md#creation-samples). Evaluate the ordinary
   function once under F1–F5 and reuse its result. A failure prevents
   creation or vetoes the batch. Never retry with new draws. A guard
   that suppresses a site also suppresses its contracts and body.
4. Sharing couples the underlying stream for like-named components.
   Within a coupling group require the same set of component names and
   primitive kinds. Bounds and deterministic transformations can differ.
   Reordering bindings leaves draws unchanged. Renaming a component
   changes its address. Exact finite enumeration conditions each integer
   range on the preceding choices. If two uses of a shared component on
   one path need different ranges, enumeration reports an unsupported
   operation. It cannot count those uses as independent draws.

| Primitive | Formal type and distribution |
| --- | --- |
| `UniformOpen(lower, upper)` | Dimensionless `real`. Use the open uniform grid and endpoint checks in [Models](models.md). |
| `UniformInt(low, high)` | Dimensionless `int`. Require integer bounds with low ≤ high. Draw uniformly over the inclusive interval without modulo bias. |

[std.random](../../stdlib/std/random.mr) supplies the predicates
`probability` and `open_unit`. Import samplers explicitly.
[std.probability.bernoulli](../../stdlib/std/probability/bernoulli.mr)
defines `bernoulli(p = p)` and `pick(low = a, high = b, p = p)`.
Both consume the named open-unit innovation `u`. The latter selects `b`
on success and `a` otherwise. The alternatives must have the same type.
[std.probability.uniform](../../stdlib/std/probability/uniform.mr)
defines `uniform_int(low = a, high = b)` with the named integer
innovation `roll`. An explicit call must supply `roll` in the inclusive
interval. The same rules apply to [pareto](../../stdlib/std/probability/pareto.mr)
and [normal](../../stdlib/std/probability/normal.mr) with their own named
innovations. The source functions define finite-precision transforms
of the open grid. No continuous law has infinite support on this grid.
A sampler requiring a variable number of fresh draws, such as a general
rejection loop, cannot be expressed by this clause.
