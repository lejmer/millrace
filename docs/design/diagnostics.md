# Diagnostics and translation

An editor and a command-line client can render the same published diagnostic
bag in different languages. Changing language requires no new semantic query.

## Compiler boundary

[Diagnostics](../../crates/millrace-diagnostics/src) owns diagnostic identities,
outcomes, spans, use identities and typed evidence. Choose the constructor
that records the evidence available at the failure site.

| Constructor | Evidence |
| --- | --- |
| `Issue::new` | Kind and primary span |
| `Issue::source` | Verbatim spelling or client input |
| `Issue::token` | Static terminal spelling from the lexer |
| `Issue::rank_loss` | Matrix dimensions and computed rank |
| `Issue::compile` | Shared `CompileError`, including nested reasons and references |

Use `ExpectedSyntax` for descriptions such as an identifier. A keyword like
`using` stays in the source language. Never pass a formatted explanation
through `Issue::source`. Use `at_use` to report a dependency failure at the
consumer while retaining the original location, related spans and evidence.

A bag sorts reports by source span, kind and occurrence. Distinct evidence
at the same occurrence retains producer order. Equality includes all the
evidence. The merge shares the original reports and removes exact duplicates.

## Rendering

[Messages](../../crates/millrace-messages/src) maps each diagnostic variant to
a message with named arguments. Render a report with
`millrace_messages::render(&issue, Locale::select("sv-SE"))`. Rust clients
can render raw errors with `render_compile`, `render_constraint`,
`render_premise`, `render_schedule` and `render_ledger`. Rust's error
`Display` implementations provide technical output for debugging.

The CLI and LSP share these renderers. They own severity labels, source
excerpts and protocol fields. Codes, byte spans, JSON keys and language
syntax stay stable. CLI help, host I/O errors and study output are outside
the diagnostic catalogue.

## Add a language

1. Create a directory named for a canonical language tag under
   [locales](../../crates/millrace-messages/locales), for example `fr` or
   `fr-CA`. Add one or more UTF-8 `.ftl` files. No Rust registration is needed.
2. Follow the [English catalogue](../../crates/millrace-messages/locales/en).
   Keep the same keys and named variables. Translators can reorder variables
   and split files by topic. Each locale has a single namespace.
3. Run `cargo test --locked -p millrace-messages`. Try the result with
   `cargo run -p millrace-cli -- --locale fr eval docs/language/examples/algebra.mr estimate`.

The [build script](../../crates/millrace-messages/build.rs) parses Fluent,
generates Rust message variants from English and checks every translation.
Malformed messages, duplicate or unknown keys and mismatched argument names
fail the build. Missing translations produce a warning so compiler changes
can proceed while translations catch up. Use standalone messages with named
variables, literals and select expressions. Arguments are text. Keep numeric
identities exact. Terms, attributes, function calls and message references
are outside the supported subset.

The renderer tries a locale, its parents and finally English for each key.
For example, `sv_SE.UTF-8` selects `sv-SE`, then `sv`, then `en`.
The binary embeds the catalogues. Each requested bundle is parsed once and
shared across threads. Unused languages require no runtime parsing.
