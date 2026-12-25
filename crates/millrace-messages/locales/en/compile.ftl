bad-observation = Output { $root } has an invalid observation. { $reason }
empty-outputs = Select at least one result.
duplicate-output = Duplicate output { $root }.
unknown-root = Unknown result { $root }.
undefined-output = Output { $root } is undefined at expression { $expression } ({ $reason }).
unknown-expression = Output { $root } references unknown expression { $expression }.
cyclic-expression = Cyclic dependency at expression { $expression }.
unbound-input = Output { $root } at { $site } references unbound input { $input }.
premise-use = Output { $root } at { $site } reads input { $input } from premise { $id } at revision { $revision }. { $reason }
constraint-use = Output { $root } uses constraint { $id } at revision { $revision }. { $reason }
column-conflict = Column { $column } has conflicting declarations { $first } and { $second }.
unsupported-operation = Output { $root } at expression { $expression } uses unsupported operation { $id } version { $version }.
validation-failed = Output { $root } at expression { $expression } failed validation. { $reason }
invalid-direct-binding = Output { $root } at { $site } cannot read input { $input }. { $reason }
invalid-premise-binding = Output { $root } at { $site } cannot read input { $input } using premise { $reference }. { $reason }

premise-missing = The selected catalogue has no declaration with this ID.
premise-stale = The catalogue contains revision { $available }. Check the declaration before updating the reference.
expected-binding = This input needs a binding. The referenced premise is a constraint.
expected-constraint = This use needs a constraint. The referenced premise is a binding.

guard-boolean = Guard { $operand } must be Boolean. It has type { $ty }.
predicate-boolean = Predicate { $operand } must be Boolean. It has type { $ty }.
boolean-equality = Boolean operands support equality only.
same-type = Comparison requires identical types. The operands have types { $left } and { $right }.
bound-conflict = The bound on { $operand } conflicts with constraint { $other } required by output { $other_root }.
impossible-comparison = The comparison cannot hold for any value in the declared input domain.
failed-comparison = Required comparison failed ({ $left } { $op } { $right }).
undefined-comparison = Cannot evaluate expression { $expression } in this requirement ({ $reason }).
proof-required = The required predicate has not been established. Execution is blocked.

branch-types = Branch types differ ({ $left } and { $right }).
invalid-floor = Cannot round down a value of type { $ty }.
invalid-zero = Invalid zero of type { $ty }.
invalid-binary = Operator { $op } cannot combine { $a } ({ $left }) and { $b } ({ $right }).

mixed-roots = The outputs have different observation contexts.
invalid-trigger = Inbox { $inbox } cannot trigger the observation.
wrong-reader = Instance { $reader } cannot read this observation.
invalid-balance = Input { $input } cannot read the balance of account { $account }.
missing-origin = Input { $input } has no origin.
invalid-destination = Input { $input } is an invalid destination.
aliased-column = Column { $column } has multiple sources.
wrong-unit = Input { $input } requires { $expected } but has { $actual }.

expression-site = expression { $id }
constraint-site = constraint { $id }
input-site = input { $id }
division-by-zero = division by zero
denominator = The denominator must be positive.
overflow = arithmetic overflow
binding-denied = Access to this input is denied.
wrong-type = Incorrect value type.
invalid-lot-size = The lot size must be a positive integer.
non-positive-price = The price must be positive.
