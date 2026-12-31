# Source, scope and binding

[Edition 1](README.md) · [Tokens](lexical.ebnf) · [Productions](syntax.ebnf)

## L1. Source and token selection

Decode strict UTF-8. Reject a byte order mark, NUL, malformed sequences
and lone carriage returns. Do not normalise text. At each position take
the longest complete match for a trivia or token alternative. A line
comment consumes from `//` up to the line ending or end of file. `///`
is documentation trivia. Spaces, tabs, LF and CRLF separate tokens.
Retain trivia for tooling and ignore it for evaluation. It cannot join two
fragments into one token. Block comments and implicit semicolons are
invalid. A position with no possible token is a lexical error.

A contiguous group of `///` lines immediately before a declaration
documents that declaration. This includes the module header, exported
declarations and declarations inside other declarations, including
fields, variants, parameters, local bindings and model members. Put
documentation above any modifiers and premise metadata. An ordinary
comment, a blank source line or another token ends the group. A comment
following code on the same line cannot document the next declaration.
Unattached comments are legal.

Remove the indentation before each `///`, the marker and one optional
ASCII space. Preserve further indentation. Join lines with LF, including
empty `///` lines between paragraphs. Treat whitespace-only documentation
as absent. The text belongs to the source revision of the declaration.
It cannot change binding, contracts or execution.

```millrace
/// A price observed at the exchange.
export type Quote
{
    /// Best price a buyer is willing to pay.
    ///
    /// Measured in öre per share.
    bid: int;

    /// Best price a seller is willing to accept.
    ask: int;
}
```

A word starts with an ASCII letter. Case is significant. The reserved
words are exactly the alphabetic terminals of [syntax.ebnf](syntax.ebnf)
except `initial`, `institutional`, `behavioural`, `observation`, `actor`,
`res`, `role`, `link`, `start`, `send`, `command`, `pop`, `count`, `sample`, `uses`,
`independent`, `shared`, `process`, `every`, `after`, `nanoseconds`,
`microseconds`, `milliseconds`, `nanosecond`, `microsecond`, `millisecond`,
`second`, `minute`, `hour`, `day`, `days`, `state`, `next`, `origin`, `dataset`, `mapping`,
`data`, `via`, `key`, `time`, `available` and `revision`. The first four spell category modifiers
immediately before `premise`. The others identify declarations, effects,
innovation bindings, coupling or timing in context. These words are ordinary identifiers elsewhere. `scenario` is reserved in both roles. Thus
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
is one token. String tokens denote compile-time text. Escape `\"`, `\\`, `\n`,
`\r` and `\t` as quote, backslash, LF, CR and tab. All other escapes fail.
Outside strings, `\` denotes left division and `'` is a postfix operator.
There are no character literals. `@` starts metadata before a premise
and denotes contraction in an expression. Angle brackets enclose explicit
generic arguments on a named callable or constructor. `?` marks a dynamic extent.
For example `A'==B` tokenises as A, transpose, equality and B. The
backslash assignment token is `\=`. The backslash has no line-continuation
meaning.

## L2. Modules and external names

Each file defines one module. Resolve its dotted path in the manifest
mapping paths to unique immutable module revisions. Directory layout
confers no visibility. Bind each revision once. Reject missing or duplicate
providers, self-imports and cycles, including cycles through re-exports.
Resolve dependencies before dependents. Declare imports after the module
header and before declarations. Their order has no significance.

| Module directive | Names introduced |
| --- | --- |
| `using p;` for a module p | Its full namespace p and all direct public names as short names. This includes explicit re-exports. |
| `using p.X;` for one public member X | X and the qualified spelling p.X. No siblings. |
| `using p.{X, Y};` | Exactly the selected public members, each as in the preceding row. |
| `export using ...;` | The same import plus publication of those short names. A whole module also publishes its namespace under its final segment, permitting downstream qualification through that module. |
| `alias b = p.X;` | A local name for an already accessible target. The qualified path alone grants no import. |
| `export alias b = p.X;` | Publish the alias. A private `using` still keeps the original name out of this module's public interface. |

Use the longest accessible module prefix, then follow exported members
and module aliases. For a directive, match an exact manifest module or
an exported member path through a manifest module. If both designate
different entities, reject the ambiguous directive. A selection starts
from a module and can select a namespace. A reference through an imported
namespace can reach only its public interface. A plain import never
forwards its names implicitly. Repeating an identical directive or a
selection name is an error. Distinct routes to the same identity and
specialisation coalesce, preserving all origins. For different targets
a short use is ambiguous and a conflicting public export is invalid.
Disambiguate with qualification and an explicit alias. Reject a local
declaration colliding with an imported short name. There is no `as` form.

`alias` accepts a type expression or a path to any visible module-level
entity, including a module, dimension, unit, space, constant, function,
predicate, model, event, mechanism, scenario or study. For a bare path
the grammar's `type` production is resolved in the target's kind. An
unapplied generic path forwards its complete parameter list. A type
application binds its supplied arguments. A parameterised alias must
expand to a type. Reject cycles even through generic substitutions.
Aliases preserve the target's kind, identity, invariants, permissions,
labels and obligations. They create no new instances or runtime work.

Only declarations marked `export` and explicit re-exports are public.
An exported alias cannot expose a private entity. Each named constituent
of a public signature, including fields, units, axes and generic bounds,
must itself be public in its defining module. Private imports of public
targets may appear in an interface. Link their identities by revision.
Validate export conflicts even for unused names. Index public signatures,
contracts, defaults and required generic definitions independently of
private implementation details.

A library supplied by the manifest must expose the same typed interface
as an ordinary module. Its external functions must declare identity,
version, effects, domain, error conditions and numerical semantics.
Calls from pure code must be pure. An unavailable implementation blocks
an affected run. Lack of a symbolic rule yields an unknown deduction.

## L3. Scopes and kinds

A module declares types, dimensions, units, quantities, axes, aliases,
constants, callables, models, mechanisms, events, scenarios and studies.
A braced declaration introduces a nested scope. There is no unbraced model. A study or scenario `using`
selects a scenario under [R1](studies.md#r1-background-and-binding).
It never imports a module.

Collect names before resolving uses in a declarative scope. Headers see
the members of their own body, including imported scenario instances.
A `func` or `predicate` header sees its parameters, module and imports. Procedure
locals follow [F2](functions.md#f2-procedural-bodies). Other bodies cannot
see them. Type positions require a type.
[Generic slots](types.md#t4-generics) determine the required kind of each
argument, including units, axes and compile-time extents. Constants, functions,
parameters, observations, inputs, state, evaluated premises, outputs and
local bindings are values. A predicate call yields a Boolean. A module,
type, scenario, study or model instance alone is never a scalar value.

Use a single declaration namespace per scope. Duplicate declarations,
overloading and shadowing of visible declarations or built-ins are
errors. Distinct scopes may use the same member name. Field names and
argument labels are local to their respective interfaces. The sole
same-name output exception is [M1](models.md#m1-model-interfaces).
A field name may coincide with a module name. In a record invariant
unqualified fields take precedence over outer names. A use of `a.b`
must be a permitted projection from the resolved `a`.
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

## L6 Compile-time text

A module-level declaration such as `const file = root + "prices.parquet";`
concatenates string literals and references to other text constants. Resolve
qualified names and imports as for other module members, including forward
references. Reject cycles. Decode escapes exactly once, preserve Unicode
and compare by exact UTF-8 bytes. No runtime strings are allocated.

Origin and rationale metadata accept one literal or a reference to a text
constant. Reject empty labels. Metadata never establishes a proof or grants
access to observations. Intern equal folded strings within a workspace. Reject dependency cycles
and diagnose allocation failure separately from invalid string contents.
