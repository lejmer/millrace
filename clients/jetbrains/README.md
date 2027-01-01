# Millrace for JetBrains IDEs

Open a trusted local project in a JetBrains IDE with IntelliJ Platform
LSP support, version 2026.2 or newer. From a checkout, see the
[build and installation instructions](../../docs/contributing/xtask.md#jetbrains-ides).
For a prebuilt ZIP, choose **Settings → Plugins → ⚙ → Install Plugin from Disk**
and select the archive for the OS and architecture of the IDE. Restart
the IDE. The plugin includes the language server and its standard library.

Place `///` lines immediately above a declaration to document it.
Use a bare `///` between paragraphs. Hover over the name or a reference
to see its documentation, including fields and parameters. Completion
suggestions also carry documentation when available.

You can open the whole repository and work in North and Sundvik together.
The server uses the same module roots as the CLI. Each project resolves
its own `contracts` module, including unsaved edits to that module.

Try opening [Sundvik](../../examples/sundvik) as a project. Open only
`experiments.mr` and use **Go to Declaration** on `Sundvik`. Rename the
scenario in the provider without saving. Check that the importer reports
the broken reference, then undo. Navigate to `std.finance` to read the
bundled library source.

Use **Quick Documentation**, **Find Usages**, **File Structure**, completion
and **Reformat Code** as usual. The IDE colour scheme controls semantic
highlighting. Related diagnostic locations are available as intention
actions. Opening a source file does not run an experiment or open a dataset.

Search **Find Action** for **Restart Millrace Language Server** or
**Show Millrace Language Server Log**. The latter opens a read-only
snapshot of recent lifecycle and error messages for this project.
If startup fails, check project trust and reinstall the archive for the
correct platform. The plugin always launches its own server.
