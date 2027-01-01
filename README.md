# Millrace

Millrace is a model-oriented scientific programming language designed for
experimental safety.

Define models, state assumptions, design experiments and test hypotheses in
the same language. Millrace checks for contradictory assumptions, broken
dependencies and information leaks that could invalidate your conclusions.

Try [ten research questions](examples/tour/README.md) to see how to derive
a threshold, challenge a hypothesis, design an experiment or replay a
decision with the information available at the time.

## Edit in a JetBrains IDE

With the [Kotlin compiler and an installed IDE](docs/contributing/xtask.md#jetbrains-ides),
run `cargo xtask jetbrains --ide PyCharm` or `cargo xtask jetbrains --ide RustRover`.
Restart the IDE, open `examples/sundvik` and use **Go to Declaration** on
`Sundvik` in `experiments.mr`. The [plugin](clients/jetbrains/README.md)
includes the Millrace language server.

## Edit in VS Code

From a checkout, run `cargo xtask vscode` with Rust, Node.js 22 or newer,
npm and the VS Code `code` command available. Reload VS Code and open
`examples/sundvik` as a trusted folder. Open `experiments.mr` and press
F12 on `Sundvik` to navigate to its declaration. The extension includes
the language server. See [installation and tests](docs/contributing/xtask.md#vs-code).

## Run a model

The [credit desk](examples/research/credit.mr) lends only when its funds
exceed its reserve. The model expresses that rule in one line.

```text
def lend = funds > reserve;
```

Install Rust with [rustup](https://rustup.rs/), then run the model from
the repository root.

```sh
cargo run --locked --release -p millrace-cli -- run examples/research/credit.mr Credit funds=5 reserve=1
```

The model returns `true` for `lend`. Change `funds=5` to `funds=1`
and run it again. With no funds above the reserve, `lend` is `false`.

See the [language guide](docs/design/syntax.md) to write your own model
or explore the [worked examples](examples/README.md).

## Reproduce the credit experiment

The adjacent manifest describes the search and the held-out observations.
Capture the experiment and check that an emitted module still matches it.

```sh
cargo run --locked --release -p millrace-cli -- research examples/research/credit.mr --bundle credit.mrb --emit proxy.mr
cargo run --locked --release -p millrace-cli -- research credit.mrb --verify-source proxy.mr
```

The example reports descriptive losses because it has no registered
holdout history. See [registered research](docs/language/empirical.md#registered-threshold-research)
for the conditions on confidence bounds. Keep bundles private because
they include the study's inputs.
