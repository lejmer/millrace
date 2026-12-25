# Source, scope and binding

[Edition 1](README.md) · [Tokens](lexical.ebnf) · [Productions](syntax.ebnf)

## L1. Source and token selection

Decode strict UTF-8. Reject a byte order mark, NUL, malformed sequences
and lone carriage returns. Do not normalise text. At each position take
the longest complete match for a trivia or token alternative. A line
comment consumes from `//` up to the line ending or end of file. `///`
is documentation trivia. Spaces, tabs, LF and CRLF separate tokens.
Discard trivia after retaining source positions. It cannot join two
fragments into one token. Block comments and implicit semicolons are
invalid. A position with no possible token is a lexical error.

A word starts with an ASCII letter. Case is significant. The reserved
words are exactly the alphabetic terminals of [syntax.ebnf](syntax.ebnf)
except `initial`, `institutional`, `behavioural` and `observation`. Those
four spell category modifiers immediately before `premise` and are ordinary
identifiers elsewhere. `scenario` is reserved in both roles. Thus
`initial` is a valid parameter, `baseline` cannot be a local and `amount`
can name both a field and a posting label. Primitive types and built-in
functions are predefined names whose tokens remain identifiers.

Integers are unsigned base-ten magnitudes. Leading zeros are decimal.
A single underscore may separate adjacent digits. A decimal has digits
on both sides of one dot. Signs are operators. `0..=1` contains an integer,
a closed range operator and an integer. A clock token has exactly two
digits on each side of `:`. Reject hours outside 00–23 or minutes outside
00–59. Longest match also applies after a type argument. Write `> =`
with a separator when closing a type before an initializer, since `>=`
is one token. String tokens occur only in metadata. Escape `\"`, `\\`, `\n`,
`\r` and `\t` as quote, backslash, LF, CR and tab. All other escapes fail.

## L2. Modules and external names

Each file defines one module. Resolve its dotted module path in a manifest
mapping paths to unique immutable module revisions. Reject a missing entry,
two providers for a path, duplicate imports, self-imports or import cycles.
A dependency graph may share a module. Bind each revision once. All
top-level declarations are private unless marked `export`. An export
exposes the declared interface, preserving all identities and constraints.
Reject an exported signature referring to a private type or economic identity.

At module scope `using a.b;` permits access to the direct exports of `a.b`
by short name and by the full path `a.b.name`. It never re-exports them.
There is no implicit transitive import. A short name with multiple matches
is ambiguous. Qualification must select exactly one provider. Reject a
module declaration that collides with an imported short name. Use the
longest imported path prefix for a qualified reference. Resolve remaining
segments as members. No search of unrelated files is allowed.

A library supplied by the manifest must expose the same typed interface
as an ordinary module. Its external functions must declare identity,
version, effects, domain, error conditions and numerical semantics.
Calls from pure code must be pure. An unavailable implementation blocks
an affected run. Lack of a symbolic rule yields an unknown deduction.

## L3. Scopes and kinds

A module declares identities, constants, callables, model and mechanism
types, event types, scenarios and studies. A braced declaration introduces
a nested scope. There is no unbraced model. A study or scenario `using`
selects a scenario under [R1](studies.md#r1-background-and-binding).
It never imports a module.

Collect names before resolving uses in a declarative scope. Headers see
the members of their own body, including imported scenario instances.
A `func` or `pred` header sees its parameters, module and imports. Procedure
locals follow [F2](functions.md#f2-procedural-bodies). Other bodies cannot
see them. Only type names may appear in type position, including currency
and instrument identities as type arguments. Constants, functions,
parameters, observations, inputs, state, evaluated premises, outputs and
local bindings are values. A predicate call yields a Boolean. A module,
type, scenario, study or model instance alone is never a scalar value.

Use a single declaration namespace per scope. Duplicate declarations,
overloading and shadowing of visible declarations or built-ins are
errors. Distinct scopes may use the same member name. Field names and
argument labels are local to their respective interfaces. The sole
same-name output exception is [M1](models.md#m1-model-interfaces).
A use of `a.b` must be a permitted projection from the resolved `a`.
A study can refer to an instance's inputs, parameters, observations,
premises and outputs subject to the study's access rights. A model can
read its own members and the exposed outputs of a contained instance
through declared links. A field projection grants no additional authority.

A module-level `const` or model-local `const` has its declared type and
one value computed at compilation. Its dependencies must be constants,
literals and pure operations or calls on such values. Reject any dependence
on an instance, observation, driver, runtime binding or unresolved external
value. Failure or nontermination within the declared compilation limit is
a compile-time error. A default `param` value has the same restrictions
but is replaceable under R1.

## L4. Dependency and identity rules

Resolve every path segment to a declaration of the required kind. Assign
distinct stable identities to definitions, instances, bindings, premise
revisions, result uses and individual references. Two references to the
same definition share its value at a given activation and binding, never
their source occurrence. Keep identities stable across formatting,
reordering of independent declarations and graph regrouping. Preserve an
explicit mapping across renames and revisions. Never reuse a retired ID.

Reject structural containment cycles and cyclic definitions or contracts
that need their own result to determine an operand or prerequisite. Include
both alternatives and all guards in these checks. A postcondition may
inspect its already computed `result`. Recursive procedure calls, explicit
iteration and reads of pre-state obey their own rules. A reference to a
later declaration alone is never a cycle.

Check formation, references, access and operand types even on dormant
paths. Only evaluate a partial operation when demanded. Select outputs by
instance and result identity. Traversal includes model requirements,
output-specific obligations, guards, calls and relevant evidence requests.
Do not impose a sibling output's requirements. A model may remain
inspectable when a particular selection fails. Keep inactive declarations,
rejected bindings and missing proofs distinguishable in inspection.

## L5. Order and faults

A logical input supplied more than once cannot be resolved by source
order. Reordering declarative items preserves meaning. Operand order,
call argument order, procedural statement order and declared event
priority are significant. Arithmetic is grouped by the grammar. Never
reassociate it solely because an algebraic identity holds.

For a concrete selection use the manifest's ordered row and result lists.
Lists must have distinct IDs. When no order is supplied, use stable ID
order. Validate required declarations and input layouts before attempting
the batch. Validate selected inputs for each instance independently of
branch demand. Within a row check applicable preconditions, evaluate
demanded outputs and check their postconditions. Within each phase follow
the selected result order, then stable use order for independent obligations
and left-to-right order within expressions. Check a shared obligation
once per identical scope. Report the first failing row and use in this
logical order even under vectorisation or parallelism. No failed batch
publishes a prefix. Additional diagnostics may follow when independent.
