# Millrace for VS Code

Open a trusted local folder containing your project and open an `.mr` file.
Millrace follows imports from open documents, including unsaved edits.
Use Go to Definition, Find All References, Hover, completion, Outline,
semantic highlighting and Format Document. Source diagnostics appear
in Problems. Opening a file does not run experiments or read their datasets.

The extension includes its own language server. Install the VSIX built
for your platform with **Extensions → Install from VSIX…**. No separate
CLI installation is needed. Use **Millrace: Show Server Log** to inspect
startup errors and **Millrace: Restart Language Server** to reconnect.
If the server is missing or incompatible, reinstall the matching VSIX.
