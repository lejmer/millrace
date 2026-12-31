# Millrace for VS Code

Open a trusted local folder containing your project and open an `.mr` file.
Millrace follows imports from open documents, including unsaved edits.
Use Go to Definition, Find All References, Hover, completion, Outline,
semantic highlighting and Format Document. Source diagnostics appear
in Problems. Opening a file does not run experiments or read their datasets.

Place `///` lines immediately above a declaration to document it.
Use a bare `///` between paragraphs. Hover over the name or a reference
to see its documentation, including fields and parameters. Completion
suggestions also carry documentation when available.

One workspace folder can contain several Millrace projects. For example,
open North and Sundvik together and use Go to Definition on `contracts`
in either project. Each resolves to its own module, just as in the CLI.

The extension includes its own language server. Install the VSIX built
for your platform with **Extensions → Install from VSIX…**. No separate
CLI installation is needed. Use **Millrace: Show Server Log** to inspect
startup errors and **Millrace: Restart Language Server** to reconnect.
If the server is missing or incompatible, reinstall the matching VSIX.
