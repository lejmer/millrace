# Millrace textual frontend

**M4 design contract.** [Edition 1](../language/README.md) defines the
language. [AR08](architecture.md#ar08-rust-workspace-boundaries) assigns
ownership. The [coverage matrix](frontend-coverage.md) identifies which
parts of the compiler already have an economic implementation. The
[roadmap](../contributing/roadmap.md#m4-written-programs-and-the-compiler) tracks delivery.
The interfaces below describe planned behaviour.

## One edit in the editor

Change `weight_b` from `0.30` to `0.70` in the
[fund](../language/examples/rebalancing.mr), keeping `weight_a = 0.40`.

1. Open a new immutable document revision. A request still reading the
   old text can finish against that revision. Its answer cannot replace
   results for the new version.
2. Highlight the changed number and recover the surrounding binding from
   syntax. Do no proof, execution lowering or experiment work for this request.
3. When asked for semantic diagnostics, update the binding and revisit
   the affected selections. The model declarations and the unrelated
   function bodies keep their meanings. The selected fixed weights now
   violate `NoLeverage`. Report `MR-C005` with the offending bindings and
   the requirement. Leave the existing model inspectable.
4. Switch the presentation locale. Reuse the same diagnostic data. Undo
   the edit and compare with a cold check of the restored document.
   Release unreachable revisions, including stale diagnostic locations.

M4.2g delivers steps 1–2 and syntax diagnostics. Binding, type and
contract queries add semantic feedback as their passes land. This example
exercises the full path once the study bindings are available in M4.8.

## Source and syntax

**Source.** Extend [millrace-source](../../crates/millrace-source/src/span.rs).
Preserve the borrowed file API, revision identity and checked half-open
UTF-8 byte spans. Add owned immutable snapshots with shared text, origin
and lazily built line indexes. Keep file identity distinct from content.
Check offsets, integer bounds and revision at every public conversion.
Convert to the negotiated editor position encoding at the boundary,
including UTF-16. Test non-BMP characters in comments, CRLF, boundaries
inside a code point or surrogate pair, invalid input and stale edits.

**Green tree.** Keep child order, token spelling, widths, trivia, missing
tokens and skipped text in the immutable tree. Store no parents, absolute
offsets, snapshot references that pin old documents, symbols or semantic
facts in shared green nodes. Preserve the final trivia at EOF. Re-emitting
a recovered tree must reproduce the input, including malformed text.
A missing token occupies zero bytes. A skipped token contributes its
actual width. Never allocate a separate owned string for every token by
default. Measure compact storage against individually shared nodes.

**Red views.** Construct typed views on demand with their green handle,
snapshot, occurrence path and start offset. Resolve parent and child
positions lazily. Two identical subtrees can have different parents,
locations and meanings. A green pointer is never a declaration or use ID.
Keep red views request-local or explicitly bounded. Traversing one path
must not materialise a parallel object graph for the file.

**Parser.** Use handwritten recursive descent with the Edition 1 precedence
levels. A parser cursor pulls from an on-demand lexer, buffering only
lookahead and tokens needed by live checkpoints. Release consumed prefixes.
Scanning a token repeatedly through lookahead must yield the same trivia
and a single diagnostic. A speculative branch can rewind its local errors.
A complete parse reaches EOF. There is no prerequisite pass building a
file-sized token vector. Enforce progress on malformed input, limit nesting,
and synchronise at declaration, statement and delimiter boundaries. Test
`0..=1`, `>=` versus `> =`, missing delimiters and an unterminated string
followed by another declaration.

**Reparsing.** Incremental queries and subtree reuse solve different
problems. Re-lex from a safe boundary before the edit. Include affected
trivia and neighbouring tokens. Reparse the smallest enclosing supported
production whose entry context and exit boundary still agree. Widen to
an ancestor or the file when tokenisation, delimiters, recovery or parser
state prevent a safe splice. Rebuild the ancestor path and share unchanged
siblings. Rebase locations for the new snapshot. Compare text, structure,
trivia, diagnostics and positions with a cold parse after every test edit.

## Query ownership

`millrace-frontend` serves both the CLI and the language server. It owns
text-specific queries and feeds the binder's shared semantic IR to
`millrace-compilation`. The latter owns the common query coordination and
semantic requests and must still build without the parser. Keep text
results in typed frontend storage. A Rust builder bypasses text completely.

| Query | Dependencies that determine reuse | Result |
| --- | --- | --- |
| Source positions | File identity, exact revision and position encoding | Checked locations via lazy indexes |
| Parse | Source revision, edition and parser options | Lossless tree and local syntax diagnostics |
| Declaration lookup | Module revision, declarations, visible imports and export interfaces | Name and occurrence index, including failed lookups |
| Bind one body or selection | Relevant syntax, enclosing scope, referenced declarations, instance and import revisions | Symbols, semantic IR, unresolved uses and source mappings |
| Check | Selected uses, semantic dependencies, domains, permissions, effective premise revisions and proof settings | Types, obligations and validated selections where possible |
| Lower | Validated selection, layout, numerical and execution contracts | Portable plan and origins |
| Render | Structured diagnostics, current source projection, locale, catalogue and client capabilities | CLI text or editor diagnostics |

An immutable compilation snapshot fixes all inputs. Compute queries on
demand and memoise completed results, including deterministic errors.
A lookup key identifies the request within that snapshot. To reuse an
answer across snapshots, validate its recorded dependencies, including
absence of a name, changed import candidates and failed resolutions.
A whole-workspace revision in every cache key defeats reuse. A body
edit need not invalidate importers when its exported contract and every
dependency those importers read remain unchanged. A trivia edit may
preserve meaning while invalidating positions. Reproject or rebuild
locations before publication.

Keep query execution separate from language-level lazy evaluation.
Checking a dormant branch still validates names, types and access.
Checking one output must never acquire a sibling's obligations. Invoking
a query cannot run an experiment, advance a clock or commit effects.
Handle recursive calls through declared signatures. Detect illegal query
cycles and mutual waits with a dependency trace.

A request owns its cancellation token. Pass read-only observation to
workers and check it during long scans, recovery, graph walks and waits.
Cancelling one waiter must leave shared work usable by other live waiters.
Wake cancelled waiters, discard abandoned partial results and allow retry.
Cancellation is a request outcome outside the four language diagnostics.
Bound retained versions, cache storage and in-flight work. Avoid retaining
a chain of complete parent snapshots. Reclaim obsolete data once readers
and bounded reuse caches release it.

## Diagnostics and editor delivery

Extend [millrace-diagnostics](../../crates/millrace-diagnostics/src/outcome.rs)
with stage-local diagnostic bags. Retain the existing stable codes, four
outcomes and pass-owned evidence. A producer may build a bag privately.
Publish an immutable result with the query. Empty bags allocate nothing.
Merge by shared references. Use stable source, stage and use order for
independent editor findings. Preserve the language's first-failure order
for evaluation. Deduplicate identical structured reports including their
use identities. Equal rendered text at two occurrences must survive.

Keep typed arguments, primary locations, related declarations, labels,
notes and suggested edits separate from display strings. `millrace-messages`
owns the [Fluent catalogues, locale fallback and rendering](diagnostics.md).
The build validates keys and named arguments. Exercise fallback and a
second locale without reparsing or checking. Clients choose presentation.
Runtime evidence and machine-readable codes remain locale-independent.

The first `millrace-lsp` supports open, change and close, incremental
document synchronisation, syntax-based highlighting through the LSP
semantic tokens protocol, document symbols and located syntax diagnostics.
Test an actual editor session plus a scripted protocol trace. Clear stale
errors on correction and close, reject outdated responses and handle
cancellation. Add formatting in M4.2h, navigation and scope completion
with binding in M4.3, and richer diagnostics as type and contract queries
arrive. The editor returns edits against a document version. It never
writes the user's buffer through a staging file.

## Bray reuse decisions

The review pins [Bray develop at cd839cd7](https://github.com/lejmer/bray/tree/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates).
Port selected implementations and regression tests into the owning Millrace
crate. Record the upstream revision, source files and adaptations with each
port. Keep applicable notices. Do not introduce a build dependency on a
Bray checkout. The table identifies the first consumer and the acceptance
check for each decision.

### Foundation utilities

`millrace-base` holds shared language-independent primitives with the
first real consumer. Keep economic IDs and inline indexing in
`millrace-core`. Keep filesystem, digest and protocol dependencies local
to the tools using them. Avoid pulling them into numerical builds.

| Bray source | Millrace decision | Check before adopting |
| --- | --- | --- |
| [text](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/text.rs), [slice](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/slice.rs) | Port shared strings and slices needed by source and bags in M4.2a–b. Use nonempty or sorted-unique forms only where the data requires that invariant. | Measure conversion copies and empty cases. Retain significant order and duplicate uses. |
| [cancellation](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/cancellation.rs) and [request tokens](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-compilation/src/fact/cancellation.rs) | Port the small `Cancellation` observer into base in M4.2c. Adapt token ownership, waits and shared interests in compilation. | Cancel before work, during a scan and during a shared wait. Retry without poisoned cache entries or leaked waiters. |
| [persistent collections](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/persistent.rs), [map](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/persistent/map.rs), [set](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/persistent/set.rs), [tree](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/persistent/tree.rs) and [iterator](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/persistent/iter.rs) | Evaluate together in M4.1c for M4.2c snapshot maps and changing sets of files or dependencies. Keep the treap internal. Use dense arrays for scan-heavy plans and per-instance data. | Compare cloning, sparse edits, shared-subtree differences and full traversal against ordered maps and dense storage. Include output allocation, long paths, deletion and dropping old versions. |
| [graph](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/graph.rs) | Evaluate iterative reachability and strongly connected components for M4.3 imports and declarations. Keep economic ordering and guarded first uses in [dependency analysis](../../crates/millrace-dependency-analysis/src/graph.rs). | Test self-loops, deep chains and disconnected components. Check edge orientation and deterministic successor order. Compare ordered maps and reverse-edge storage with dense indices. |
| [digest](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/digest.rs) and [hex](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/hex.rs) | Use streaming SHA-256 for file content and evaluate the BLAKE3 writer for versioned package and cache fingerprints in M4.9. Keep in-memory edits keyed by revision. | Pin the input encoding, domain, edition and schema. Test chunking, ordering, changed settings and cross-process reproducibility. A digest alone establishes no binding identity. |
| [directory](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/directory.rs) and [file staging](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/file_staging.rs) | Adapt separately at CLI output and package publication in M4.4 and M4.9. Distinguish exclusive rename, atomic replacement of rebuildable output and durable writes of user-owned files. | Test existing destinations, permissions, failed promotion, cleanup and concurrent readers. Bound retries, use a Millrace staging prefix and check platform-specific behaviour. Keep blocking I/O off editor request processing. |
| [path](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/path.rs) and [JSON errors](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-base/src/json.rs) | Use portable relative-path checks at the M4.9 package boundary. Adapt structured decode failures where the M4.2g protocol needs them. | Reject traversal and ambiguous path forms. Preserve failure location and structured cause. Keep workspace URIs distinct from package paths. |

The persistent map shares unchanged subtrees. Cloning the root is constant
work. Updating a shared path costs work proportional to its height and
can copy values along that path. Its hash-derived priorities do not give
a worst-case logarithmic height guarantee. Measure adversarial shapes
and the allocated difference list. Prefer it only where revision sharing
pays for construction, scans and retained history.

### Compiler and editor

| Bray source | Transfer to Millrace |
| --- | --- |
| [source snapshots](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-source/src/snapshot.rs) and [line index](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-source/src/line_index.rs) | Port the reusable storage, newline and offset machinery first. Adapt source identity, revisions and span checks to the existing public API. |
| [green storage](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-syntax/src/green.rs) and [typed wrappers](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-syntax/src/node/definition.rs) | Reuse width, child, trivia and recovery conventions. Supply Edition 1 kinds and lazy red navigation. Measure node layout before committing to per-node allocations. |
| [token source](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-parser/src/lexer/token_source.rs), [cursor](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-parser/src/cursor.rs) and [parser state](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-parser/src/parser/state.rs) | Reuse the pull interface, checkpoint and recovery patterns. Implement the Millrace grammar and measure maximum buffered lookahead. |
| [diagnostic bags](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-diagnostics/src/bag.rs) and [rendering](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-messages/src/renderer/rendering.rs) | Port persistent aggregation and catalogue mechanics. Preserve Millrace's codes, obligations and evidence. |
| [compilation snapshots](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-compilation/src/compilation/snapshot.rs) and [facts](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-compilation/src/fact.rs) | Adapt revision reuse, dependencies and cancellation. Define keys around Millrace declarations, studies, selections and validated plans. |
| [workspace edits](https://github.com/lejmer/bray/blob/cd839cd7bc0b5ec92ab9d563b4eab0d5a5715bfa/crates/bray-lsp/src/workspace/sources.rs) | Adapt document updates and source position conversion. Use Millrace queries for every editor result. |

## Performance evidence

Apply [P09](performance.md#p09-require-evidence-for-performance-sensitive-changes)
to each implemented slice. Use the same source, edits and requested results
for both versions. Compare against a cold build and a simple full rebuild
on the same revision. Report release toolchain, hardware, sample spread,
time, allocations, peak live and retained bytes and teardown.

- Vary file count, declaration fan-out, expression depth, malformed runs
  and trivia density. Record bytes per token, bytes per node, allocations,
  maximum lookahead and time to the first requested diagnostic.
- Compare a whitespace edit, literal change, new import, signature change,
  deleted symbol and broken delimiter. Record rescanned bytes, rebuilt
  nodes, invalidated and recomputed queries, cache hits and fallback scope.
- Hold an old snapshot during a long edit sequence, release it and measure
  residual memory. Compare cancellation latency for a solitary request
  and two waiters. Include time to publish current editor diagnostics.
- Require cold and incremental agreement on syntax, locations, stable uses,
  inferred types, obligations and selected results. A faster stale answer
  fails the check. Report new costs separately from avoided work.

## Implemented interfaces

The [simulation interface](dynamics.md) adds `simulate` to the CLI.
`check` and editor diagnostics bind mechanism bodies and stateful models
without requiring a job. Required parameters can defer initializer values
to job construction. The job resolves instances, observation sources,
schedules, currency identities, driver keys and transfer authority. Compile
the same activation routines for all instances of a declaration in one
job. VM execution uses one reusable worker per distinct program.

```mermaid
flowchart TD
    LSP --> frontend
    LSP --> messages
    frontend --> compilation
    frontend --> studies
    studies --> compilation
    studies --> experiments
    frontend --> parser
    parser --> syntax
    syntax --> source
    messages --> diagnostics
    diagnostics --> source
    compilation --> base
    parser --> base
```

Arrows show selected crate dependencies. The parser owns the cursor,
which requests a significant token and at most one successor. The lexer classifies the exact `TokenKind` once. Only it knows token
spellings. Parser expectations, lookahead and precedence tests use enum
values. Green storage retains exact kinds alongside broad categories.
Lookahead stores the kind of a single leading trivia run. Mixed whitespace
and comments are replayed into the tree when the token is consumed.
A successful top-level boundary is a restart checkpoint. A changed
prefix resumes from the last matching boundary and may attach an exact
unchanged suffix only in the same import context. A malformed previous
revision forces a cold parse. Every failed production inserts a missing
leaf or consumes skipped input, with a nesting budget of 64.

`Workspace::update` returns a persistent file directory.
`Workspace::parse(file, cancellation)` shares a `Query<Parsed>` per
immutable file revision. An edited document can retain one previous
answer until parsing succeeds. There is no chain of prior workspaces.
A cancelled producer can retry and a live second reader keeps the work
alive. `SyntaxNode` borrows its document and green page. Parent and
sibling jumps require no allocation. Byte positions and diagnostic
occurrences stay revision-local. Rendering uses the requested locale.

Run `cargo build --locked --release -p millrace-lsp` from the repository
root. Register `millrace-lsp` as a stdio server for `*.mr`. Use its full
path if the executable is outside `PATH`. This example uses Neovim with
a recent built-in LSP client and `millrace-lsp` on `PATH`.

```lua
vim.filetype.add({ extension = { mr = "millrace" } })
vim.lsp.config("millrace", {
    cmd = { "millrace-lsp" },
    filetypes = { "millrace" },
    root_markers = { ".git" },
})
vim.lsp.enable("millrace")
```

`python crates/millrace-lsp/tests/editor.py` exercises the stdio protocol.
The formatter edits indentation and preserves token boundaries and comments.
The server serialises edits and publishes versioned diagnostics. Read-only
requests use frozen snapshots on a bounded worker queue. The client must
discard stale formatting responses if its buffer changed while waiting.
Editor and embedded host requests share a 32-job queue. A full queue
returns JSON-RPC error `-32000` so the reader can still accept cancellation.
Only an accepted source update registers a document. The stdio reader
accepts one Content-Length per message and allocates as bytes arrive. Missing or ambiguous lengths
terminate the stream because the next message boundary is unknown.

## M11.0. Editor and language server readiness

The [first release](../contributing/roadmap.md#m11-integrated-release) requires installable
VS Code and JetBrains clients. Exercise both before M11.1 freezes the
interfaces. Keep the stdio transcript and other editors supported.

**Baseline.** At `a53fc25`, the [editor transcript](../../crates/millrace-lsp/tests/editor.py)
passes when both sides of an import are open. Start a fresh server with
`examples/sundvik` as the workspace folder and open only
[`experiments.mr`](../../examples/sundvik/experiments.mr). The server
reports three unresolved imports (`MR-B002`). The CLI checks 18 files
with no warnings. Use this discrepancy as the first regression case.

### Implementation

[Install the extension](../contributing/xtask.md#vs-code) with `cargo xtask vscode`.
The [TypeScript client](../../clients/vscode/src/extension.ts) launches only
the executable inside the VSIX, checks the server identity and version,
and watches `.mr` files in trusted local workspaces. Changing workspace
folders restarts the server with the current buffers. The log and restart
commands remain available after a failed start.

Each workspace folder owns a persistent frontend snapshot. The CLI
and server share the import candidate walk in `millrace_frontend::imports`.
Start at open files and follow declared paths only. Cache missing candidates
until a file event arrives or the path becomes unreachable. Restrict disk
reads to regular files inside the canonical workspace folder. Without a
folder, use open buffers and the bundled standard library only. Opening an
imported file overlays the disk revision. Closing it restores the disk
source if another open file still needs it. Compare dependents in both
revisions so a removed dependency still invalidates its importers.

An explicitly supplied standard module takes precedence over its bundled
counterpart regardless of load order. Match the declared module path, so
an unsaved edit to `stdlib/std/collections.mr` becomes the definition of
`std.collections` in that workspace. A broken body still shadows the bundle.
Renaming or closing the last local declaration restores the bundled module.
Two authored declarations of the same module still produce `MR-B001`.
Read-only library documents continue to show the shipped sources.

Requests use immutable snapshots. A changed project invalidates pending
answers with LSP ContentModified. Diagnostics carry the document version,
including in diagnostic data for clients that discard the envelope during
conversion. The client also checks the buffer version after formatting.
Hover requests infer model definitions through a lazy per-model side
table. References search the existing binding links in the loaded graph.
Unopened reverse dependents outside that graph are outside the search.
Virtual `millrace:/std/…mr` documents resolve only to embedded sources.

The parser records a contextual word's grammatical role on the green
leaf and retains its exact lexical token kind. In `time time: Instant;`,
the first word is a keyword and the second names a field. The binding
index resolves names for semantic highlighting, including imported
declarations. Model, dataset and other type names use the LSP `type`
category. Primitive types from the compiler catalogue use `keyword` in
type positions. A parameter named `int` still receives `parameter` at
its declaration and uses. Editors consume the server's legend and
choose colours through their themes.

### JetBrains integration

The [Kotlin plugin](../../clients/jetbrains/README.md) uses the IntelliJ
Platform LSP client. The IDE needs a file in its program structure interface
(PSI) to apply the language's editor actions. Keep the PSI flat. A small
lexer distinguishes comments and quoted text from delimiters for local
pairing and editing. Rust owns grammatical roles and name resolution.
Enable semantic tokens explicitly for Millrace files and use the native
theme keys. Preserve diagnostic codes and offer navigation to related spans.

Start the bundled server over stdio in trusted projects. When an IDE opens
a folder without content roots, send the project directory as the workspace
folder. The server registers a single `**/*.mr` watch after initialisation
with clients advertising dynamic watch support. Both editors use this
registration. IDE document versions guard published diagnostics, and the
server rejects requests invalidated by edits to dependencies.

The plugin JAR carries the standard library source from the same checkout.
Map `millrace:/std/…mr` to read-only JAR entries and back. Only standard
module paths are accepted. This keeps navigation synchronous in the IDE
without a blocking server request. VS Code uses the asynchronous
`millrace/library` provider.

### Declaration documentation

Read [documentation comments](../language/source.md#l1-source-and-token-selection)
from the leading trivia of the resolved declaration in the immutable
syntax snapshot. An exported declaration includes its outer modifier.
The hover appends the text below the signature. Completion uses the
visible declaration for each label, so local bindings take precedence.
Both use plain text, including for third-party sources. Protocol clients
need no independent comment parser. No documentation strings enter the
execution plan or the retained symbol tables.

### Authoring requirements

1. **Project loading.** Share project discovery and import resolution
   with the CLI. Keep unsaved buffers authoritative over disk snapshots.
   On close, restore the disk version if it exists. Invalidate affected
   importers on edits, creates, deletes and renames. Isolate unrelated
   workspace roots, including projects with identical module names.
2. **Editor clients.** Keep each integration under `clients/`. Register
   `.mr` files, comments and bracket pairs. Use the standard language
   client over stdio with `millrace-lsp`. Keep parsing, name resolution,
   formatting and diagnostics in the shared Rust frontend. Provide a
   server log, a restart command and actionable setup errors. Respect
   workspace trust. Opening a document must never launch a study,
   read research datasets or run a workspace-supplied executable.
3. **Authoring.** Exercise highlighting, completion, document symbols,
   go to definition, formatting and live diagnostics. Add hover with
   inferred types and units, and find references across modules through
   shared queries. Navigate standard library definitions as well as local
   source. Preserve diagnostic codes, severity, related locations and
   locale. Only publish results or apply edits for the current revision.

### Release checks

- **M11.0, installed editors.** Run `cargo xtask vscode --test` and
  `cargo xtask jetbrains --test` with the packaged VSIX and ZIP in
  separate clean profiles. In each editor, open Sundvik's entry file
  alone, follow `Sundvik` to its definition and change the export without
  saving. Verify the importer updates, undo the edit and close the tab.
  Repeat with an external file change. The project must recover without
  a reload. Repeat the authoring tasks with users before the freeze.
- **M11.0, diagnostic agreement.** Reuse the [research tour](../../examples/tour/README.md)
  and [diagnostic cases](../../crates/millrace-cli/tests/tour/diagnostics.rs).
  Remove the duration factor in the storage model. Check that the editor
  and CLI identify the same unit mismatch on identical source, then fix
  it and verify the error clears. Include warnings, Unicode, CRLF and
  unsaved changes. Compare locations after converting byte spans to
  UTF-16. Keep run-dependent findings separate from source diagnostics.
- **M11.1–M11.2, compatibility and reliability.** Document supported
  editor and server versions. Test absent and incompatible servers,
  restart with dirty buffers, rapid edits, cancellation, stale replies
  and shutdown. Retain the stdio transcript for protocol regressions.
  Record cold start, edit-to-diagnostic latency, request latency and
  retained memory over repeated open/edit/close cycles under [P09](performance.md#p09-require-evidence-for-performance-sensitive-changes).
- **M11.3, distribution.** Supply the VSIX, JetBrains ZIP, matching server and offline
  installation instructions for each supported target. Repeat the session
  on a second machine with only release artifacts. Record versions,
  commands and outcomes. Keep headless CLI use independent of either editor.

## Symbol ownership

`millrace-symbols` owns `Symbol`, `Scope`, `ModuleScopes`, generic
`Parameters` and `TypeInstances`. These data structures have no syntax or
parser dependency. The binder fills the tables and resolves names. Its
`Index` joins the shared scopes to revision-specific syntax ordinals and
navigation spans. Sharing a target through public and private routes does
not give a syntax occurrence a second semantic identity.

`LocalScope` and `MemberScope` associate names with checked routine
slots and model definitions. `LexicalScope` accepts a caller-provided
occurrence type for editor queries. A binding becomes visible after
its initialiser. A loop variable is visible only in its block.
The index and completion queries use the same source-order walk.

## Command-line boundary

`millrace-cli` uses Clap derives for subcommands, reusable arguments,
value validation, help and usage errors. The driver owns process I/O.
`millrace-frontend` loads the standard module, indexes source revisions
and coordinates queries. The same `ModelProgram` API prepares the
selected model for the CLI and for Rust callers. Decimal magnitudes
are decoded by `Rational::from_decimal` in `millrace-numerics`.

The human renderer implements the codespan-reporting `Files` interface
over source snapshots. A file ID includes its revision, so labels cannot
silently refer to a newer document. JSON Lines uses the same primary
and related spans. Byte ranges are half-open and zero-based. Human and
JSON locations are one-based. LSP positions use the negotiated encoding.
Compiler diagnostics go to stderr, program output to stdout. Clap handles
its own usage errors and exits with status 2. Compilation and execution
errors exit with status 1. A warning or open proof alone is successful.
