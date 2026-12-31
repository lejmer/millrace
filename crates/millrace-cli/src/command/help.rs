//! Help examples run from a source checkout. Integration tests exercise
//! the examples through the real CLI so command and flag changes stay visible.
pub const START: &str = "Start with a source file
  millrace check examples/research/credit.mr
  millrace inspect examples/research/credit.mr Credit
  millrace run examples/research/credit.mr Credit funds=5 reserve=1

Use -h for a quick reference or --help for examples.
Try 'millrace help study' to run a declared experiment.";

pub const CHECK: &str = "Examples
  millrace check examples/research/credit.mr
  millrace check docs/language/examples/rebalancing.mr -v

Pass all source files together, entry file first. Use -v to list targets.
Try 'millrace help inspect' to see a model's inputs and outputs.";

pub const INSPECT: &str = "Examples
  millrace inspect examples/research/credit.mr Credit
  millrace inspect examples/research/credit.mr Credit --out lend -v
  millrace inspect docs/language/examples/rebalancing.mr LotSizeEffect

Inspect a model's interface and execution plan without running it.
For an experiment, query or hypothesis, see the observation plan without
opening data files. Use 'check -v' to find declarations in the entry file.";

pub const RUN: &str = "Examples
  millrace run examples/research/credit.mr Credit funds=5 reserve=1
  millrace run examples/research/credit.mr Credit funds=5 reserve=1 --out lend

Use storage units, fractions or JSON arrays. Complex values use [real,imag].
Quote arrays when your shell treats brackets or spaces specially.
Use --out NAME to select a result and -o DIR to save analytical tables.
Try 'millrace help inspect' to find the binding names.";

pub const EVAL: &str = "Examples
  millrace eval docs/language/examples/algebra.mr variance
  millrace eval docs/language/examples/algebra.mr estimate --evidence
  millrace eval examples/numerics/volatility.mr reduced --solve

For a model that takes named inputs, try 'millrace help run'.";

pub const STUDY: &str = "Examples
  millrace study examples/sundvik/hypotheses.mr RentComesFirst
  millrace study docs/language/examples/rebalancing.mr LotSizeEffect
  millrace study docs/language/examples/rebalancing.mr LargerLotsReduceDemand --explain

Pass a declared experiment, query or hypothesis. Find names with 'check -v'.
Use --save and --resume only with a minimal support search.
Try 'millrace help emit' to extract a study into editable source.";

pub const SIMULATE: &str = "Examples
  millrace simulate examples/sundvik/experiments.mr --for 1d
  millrace simulate examples/dynamics/sectors.mr --for 5h
  millrace simulate examples/dynamics/sectors.mr --for 1w -o week

Use --for with ns, us, ms, s, m, h, d or w, or quote the words, e.g. --for \"5 hours\".
Source calendars also accept mo and y. Sundvik defaults to its full calendar year.
Use --through for an inclusive tick instead. Use --emit-job FILE to save the resolved inputs.
Use -v for retained activity or -o DIR for detailed tables (Parquet by default).
Try 'millrace help compare' to change a policy on the same random draws.";

pub const RESEARCH: &str = "Examples
  millrace research examples/research/credit.mr --assumptions
  millrace research examples/research/credit.mr --bundle credit.mrb
  millrace research credit.mrb

The adjacent JSON file supplies the model, search domain and evidence.
Model verification and held-out predictions answer separate questions.
Use --format json for the report or -o DIR for tables. Bundles include private inputs.";

pub const COMPARE: &str = "Study revisions
  millrace emit docs/language/examples/rebalancing.mr LotSizeEffect -o revision.mr
  millrace compare docs/language/examples/rebalancing.mr revision.mr LotSizeEffect

Paired simulation
  millrace compare examples/sundvik/experiments.mr PayrollBridge --for 1d
  millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json --explain

Use two standalone files and a study name for a revision comparison.
Choose a named policy for its calendar year or use --against for an external policy.
Use --for 1w or --through TICK to end on a complete reporting period.
The default is one pair. Use --replicates for more.
Try 'millrace help simulate' to inspect a single path.";

pub const FMT: &str = "Example
  millrace fmt examples/research/credit.mr

Only source goes to stdout. The input file stays unchanged.
Use 'millrace check' to validate the program.";

pub const EMIT: &str = "Examples
  millrace emit docs/language/examples/rebalancing.mr LotSizeEffect
  millrace emit docs/language/examples/rebalancing.mr LotSizeEffect -o selected.mr

Without -o, only source goes to stdout. With -o, choose a new file.
Try 'millrace check selected.mr' to check the extracted study.";

pub const PACKAGE: &str = "Example
  millrace package examples/research/credit.mr credit.pkg

Include dependencies with --lib. Choose a new destination file.
Run 'millrace verify credit.pkg' to check the packaged modules.";

pub const VERIFY: &str = "Example
  millrace verify credit.pkg

First run 'millrace package examples/research/credit.mr credit.pkg'.
Verification checks package integrity and source diagnostics.
It does not establish who built the package.";

pub const HOST: &str = "For clients
  Start this command from a client with private stdin and stdout pipes.
  Keep the initial grant secret. Do not copy the response into a log.

For interactive use, try 'millrace help study' or 'millrace help simulate'.";
