# Millrace

Millrace is a programming language for modelling economic systems. You can
write a decision rule in a `.mr` file, test it against data, and simulate
how it affects other participants over time.

Try [ten research questions](examples/tour/README.md) to see how to derive
a threshold, challenge a hypothesis, design an experiment or replay a
decision with the information available at the time.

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
