bad-observation = Utdata { $root } har en ogiltig observation. { $reason }
empty-outputs = Välj minst ett resultat.
duplicate-output = Utdata { $root } har valts flera gånger.
unknown-root = Okänt resultat { $root }.
undefined-output = Utdata { $root } är odefinierade vid uttryck { $expression } ({ $reason }).
unknown-expression = Utdata { $root } refererar till ett okänt uttryck { $expression }.
cyclic-expression = Cykliskt beroende vid uttryck { $expression }.
unbound-input = Utdata { $root } i { $site } refererar till obunden indata { $input }.
premise-use = Utdata { $root } i { $site } läser indata { $input } från premiss { $id } i revision { $revision }. { $reason }
constraint-use = Utdata { $root } använder villkor { $id } i revision { $revision }. { $reason }
column-conflict = Kolumn { $column } har motstridiga deklarationer { $first } och { $second }.
unsupported-operation = Utdata { $root } i uttryck { $expression } använder operation { $id } i version { $version } som inte stöds.
validation-failed = Valideringen av utdata { $root } vid uttryck { $expression } misslyckades. { $reason }
invalid-direct-binding = Utdata { $root } i { $site } kan inte läsa indata { $input }. { $reason }
invalid-premise-binding = Utdata { $root } i { $site } kan inte läsa indata { $input } med premiss { $reference }. { $reason }

premise-missing = Den valda katalogen saknar en deklaration med detta ID.
premise-stale = Katalogen innehåller revision { $available }. Kontrollera deklarationen innan du uppdaterar referensen.
expected-binding = Denna indata kräver en bindning. Den angivna premissen är ett villkor.
expected-constraint = Här krävs ett villkor. Den angivna premissen är en bindning.

guard-boolean = Skyddsvillkoret { $operand } måste vara booleskt. Det har typen { $ty }.
predicate-boolean = Predikatet { $operand } måste vara booleskt. Det har typen { $ty }.
boolean-equality = Booleska operander kan bara jämföras för likhet.
same-type = Jämförelsen kräver identiska typer. Operanderna har typerna { $left } och { $right }.
bound-conflict = Gränsen för { $operand } strider mot villkor { $other } som krävs av utdata { $other_root }.
impossible-comparison = Jämförelsen kan inte vara sann för något värde i det deklarerade indataintervallet.
failed-comparison = Jämförelsen uppfylldes inte ({ $left } { $op } { $right }).
undefined-comparison = Uttryck { $expression } kan inte beräknas i detta krav ({ $reason }).
proof-required = Det nödvändiga predikatet har inte bevisats. Körningen är blockerad.

branch-types = Grenarna har olika typer ({ $left } och { $right }).
invalid-floor = Det går inte att avrunda ett värde av typen { $ty } nedåt.
invalid-zero = Ogiltigt nollvärde av typen { $ty }.
invalid-binary = Operatorn { $op } kan inte kombinera { $a } ({ $left }) och { $b } ({ $right }).

mixed-roots = Utdata har olika observationskontexter.
invalid-trigger = Inkorg { $inbox } kan inte utlösa observationen.
wrong-reader = Instans { $reader } kan inte läsa observationen.
invalid-balance = Indata { $input } kan inte läsa saldot på konto { $account }.
missing-origin = Indata { $input } saknar ursprung.
invalid-destination = Indata { $input } är ett ogiltigt mål.
aliased-column = Kolumn { $column } har flera källor.
wrong-unit = Indata { $input } kräver { $expected } men har { $actual }.

expression-site = uttryck { $id }
constraint-site = villkor { $id }
input-site = indata { $id }
division-by-zero = division med noll
denominator = Nämnaren måste vara positiv.
overflow = aritmetiskt spill
binding-denied = Åtkomst till dessa indata nekades.
wrong-type = Felaktig värdetyp.
invalid-lot-size = Poststorleken måste vara ett positivt heltal.
non-positive-price = Priset måste vara positivt.
