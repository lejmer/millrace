mod help;
pub mod horizon;

use clap::{Args, Parser, Subcommand, ValueEnum, builder::TypedValueParser};
use std::path::PathBuf;
use std::str::FromStr;

/// Resolve against the invocation directory. The output need not exist yet.
pub fn output_path() -> impl TypedValueParser<Value = PathBuf> {
    clap::builder::PathBufValueParser::new().try_map(std::path::absolute)
}

/// Build, run and compare economic models in Millrace Edition 1.
#[derive(Parser)]
#[command(name = "millrace", version, arg_required_else_help = true, after_help = help::START, max_term_width = 96)]
pub struct Cli {
    /// Diagnostic output on stderr.
    #[arg(long, global = true, help_heading = "Global options", value_enum, default_value_t = Format::Human)]
    pub diagnostic_format: Format,
    /// Control terminal colours.
    #[arg(long, global = true, help_heading = "Global options", value_enum, default_value_t = Colour::Auto)]
    pub color: Colour,
    /// Report and diagnostic language, e.g. en or sv. Defaults to the process locale.
    #[arg(long, global = true, help_heading = "Global options", value_name = "TAG")]
    pub locale: Option<String>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Format {
    Human,
    Json,
}

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Colour {
    Auto,
    Always,
    Never,
}

#[derive(Subcommand)]
pub enum Command {
    /// Serve the private JSON Lines protocol for clients.
    #[command(display_order = 13, before_long_help = help::HOST)]
    Host {
        /// Include localised display labels in the owner greeting.
        #[arg(long)]
        client_labels: bool,
        /// Exclusive replay journal for durable sessions.
        #[arg(long)]
        store: Option<PathBuf>,
        /// Replay journal size limit in bytes.
        #[arg(long, default_value_t = usize::MAX, hide_default_value = true)]
        audit_bytes: usize,
        /// Aggregate host admission budget in bytes.
        #[arg(long, default_value_t = usize::MAX, hide_default_value = true)]
        memory_bytes: usize,
        /// Maximum unconsumed evidence records per reader before resync.
        #[arg(long, default_value_t = usize::MAX, hide_default_value = true)]
        lag: usize,
    },
    /// Compare study revisions or simulate a policy change.
    #[command(
        display_order = 8,
        before_long_help = help::COMPARE,
        override_usage = "millrace compare [OPTIONS] <LEFT> <RIGHT> <NAME>\n       millrace compare [OPTIONS] <LEFT> --against <POLICY.json>\n       millrace compare [OPTIONS] <LEFT> <EXPERIMENT>",
    )]
    Compare {
        #[command(flatten)]
        presentation: Presentation,
        /// Original study module or simulation source.
        left: PathBuf,
        /// Revised study module or a named intervention in the source.
        #[arg(required_unless_present = "against", conflicts_with = "against")]
        right: Option<PathBuf>,
        /// Study declared in both modules. Omit with --against.
        #[arg(conflicts_with_all = ["against", "through", "duration"])]
        name: Option<String>,
        #[command(flatten)]
        pairing: Pairing,
        /// Maximum derivation steps per study revision.
        #[arg(long, default_value_t = std::num::NonZeroUsize::MAX, hide_default_value = true, conflicts_with = "against", help_heading = "Study revisions")]
        steps: std::num::NonZeroUsize,
        /// Publish the versioned report exclusively instead of writing to stdout.
        #[arg(long, conflicts_with = "format")]
        export: Option<PathBuf>,
    },
    /// Find a prediction rule and test it against held-out data.
    #[command(display_order = 7, before_long_help = help::RESEARCH)]
    Research {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// Defaults to the input file with its extension changed to .json.
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Load feature and label vintages from Parquet or CSV with empty inline series.
        #[arg(long, conflicts_with = "assumptions")]
        observations: Option<PathBuf>,
        /// Seal the source, manifest, observations and finding for offline replay.
        #[arg(long, conflicts_with = "assumptions", value_name = "FILE.mrb")]
        bundle: Option<PathBuf>,
        /// Create a new editable module when a mechanism is reproduced.
        #[arg(long)]
        emit: Option<PathBuf>,
        /// Compare an emitted module with a verified research bundle.
        #[arg(long, conflicts_with_all = ["assumptions", "bundle", "emit"])]
        verify_source: Option<PathBuf>,
        /// List effective code and data assumptions matching a substring.
        #[arg(long, conflicts_with = "emit", num_args = 0..=1, default_missing_value = "")]
        assumptions: Option<String>,
    },
    /// Simulate a scenario for a duration or through a final tick.
    #[command(display_order = 6, before_long_help = help::SIMULATE)]
    Simulate {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// External job. Otherwise select the source deployment, then a sibling JSON file.
        #[arg(long, conflicts_with = "experiment")]
        manifest: Option<PathBuf>,
        /// Named simulation experiment or intervention from the entry module.
        #[arg(long)]
        experiment: Option<String>,
        /// Save the resolved input job for replay.
        #[arg(long)]
        emit_job: Option<PathBuf>,
        /// Override the random seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Override the realisation index.
        #[arg(long)]
        replicate: Option<u64>,
        #[command(flatten)]
        horizon: horizon::Horizon,
        /// Pause immediately after an existing batch without changing the integration horizon.
        #[arg(long, requires = "save", value_names = ["TICK","BATCH"], num_args = 2)]
        pause_after: Vec<u64>,
        /// Continue from a saved simulation checkpoint.
        #[arg(long)]
        resume: Option<PathBuf>,
        /// Store settled trades in a new directory (reuse it with --resume). Requires trace=false.
        #[arg(long, value_name = "DIR")]
        trade_archive: Option<PathBuf>,
        /// Write a new checkpoint exclusively.
        #[arg(long)]
        save: Option<PathBuf>,
    },
    /// Run an experiment, query or hypothesis declared in source.
    #[command(display_order = 5, before_long_help = help::STUDY)]
    Study {
        #[command(flatten)]
        presentation: Presentation,
        /// Include the declared model premises and their origins.
        #[arg(long)]
        assumptions: bool,
        /// Include additional witnesses and derivation details.
        #[arg(long)]
        explain: bool,
        #[command(flatten)]
        input: Input,
        /// Study declaration in the entry module.
        name: String,
        #[command(flatten)]
        job: StudyJob,
        /// Save an offline study recipe and input fingerprints in a new .mrb file.
        #[arg(long, value_name="FILE", conflicts_with_all=["save","resume","input_root"])]
        bundle: Option<PathBuf>,
        /// Include complete input files that you may redistribute.
        #[arg(long, requires = "bundle")]
        embed_inputs: bool,
        /// Authorize local input resolution for a reference-only .mrb replay.
        #[arg(long, value_name="DIR", conflicts_with_all=["save","resume","fitting","branches","steps"])]
        input_root: Option<PathBuf>,
        /// Pause pricing after this many pairs per comparison and write --save.
        #[arg(long, requires_all=["calibrate","save"],value_name="PAIRS")]
        pause_after: Option<u64>,
        /// Resume a trusted support frontier or pricing checkpoint from the same sources.
        #[arg(long)]
        resume: Option<PathBuf>,
        /// Save the support frontier or paused pricing run to a new file.
        #[arg(long)]
        save: Option<PathBuf>,
    },
    /// Evaluate a constant or zero-argument function.
    #[command(display_order = 4, before_long_help = help::EVAL)]
    Eval {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// Constant or zero-argument routine in the entry module.
        name: String,
        /// Execute a std.numerics problem with the declared bounds and method.
        #[arg(long, conflicts_with = "evidence")]
        solve: bool,
        /// Show solve method, effective rank and squared residuals in column order.
        #[arg(long)]
        evidence: bool,
    },
    /// Check source files and discover what you can run.
    #[command(display_order = 1, before_long_help = help::CHECK)]
    Check {
        #[command(flatten)]
        presentation: Presentation,
        #[arg(required = true, value_name = "FILE")]
        /// Entry file followed by any additional modules.
        files: Vec<PathBuf>,
    },
    /// Write reindented source to stdout.
    #[command(display_order = 9, before_long_help = help::FMT)]
    Fmt {
        #[command(flatten)]
        feedback: Feedback,
        /// Source file to reindent without editing it.
        file: PathBuf,
    },
    /// Extract one study and its dependencies as source.
    #[command(display_order = 10, before_long_help = help::EMIT)]
    Emit {
        #[command(flatten)]
        feedback: Feedback,
        #[command(flatten)]
        input: Input,
        /// Experiment, query or hypothesis to extract.
        name: String,
        /// Create a new file exclusively. Relative paths start in the working directory. Defaults to stdout.
        #[arg(short, long, value_name = "FILE", value_parser = output_path())]
        output: Option<PathBuf>,
    },
    /// Bundle source modules into a new package file.
    #[command(display_order = 11, before_long_help = help::PACKAGE)]
    Package {
        #[command(flatten)]
        feedback: Feedback,
        #[command(flatten)]
        input: Input,
        /// New package file. Existing files are never overwritten.
        destination: PathBuf,
    },
    /// Check the integrity and contents of a source package.
    #[command(display_order = 12, before_long_help = help::VERIFY)]
    Verify {
        #[command(flatten)]
        presentation: Presentation,
        /// Existing Millrace source package.
        package: PathBuf,
    },
    /// Inspect a model’s execution plan or a study’s declared observation sources.
    #[command(display_order = 2, before_long_help = help::INSPECT)]
    Inspect {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// Name of a model, experiment, query or hypothesis.
        target: String,
        /// Select one model output and its obligations. Only valid for models.
        #[arg(long = "out", value_name = "NAME")]
        output: Option<String>,
    },
    /// Run a model with named inputs and parameters.
    #[command(display_order = 3, before_long_help = help::RUN)]
    Run {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// Name of a model in the entry module.
        model: String,
        /// Select one output and its obligations.
        #[arg(long = "out", value_name = "NAME")]
        output: Option<String>,
        /// Bind one or more inputs and parameters.
        #[arg(value_name = "NAME=VALUE")]
        bindings: Vec<Binding>,
        /// Show solve method, effective rank and squared residuals in column order.
        #[arg(long)]
        evidence: bool,
    },
}

impl Command {
    pub fn feedback(&self) -> Option<&Feedback> {
        match self {
            Self::Fmt { feedback, .. } | Self::Emit { feedback, .. } | Self::Package { feedback, .. } => Some(feedback),
            _ => self.presentation().map(|settings| &settings.feedback),
        }
    }

    pub fn presentation(&self) -> Option<&Presentation> {
        match self {
            Self::Study { presentation, .. }
            | Self::Compare { presentation, .. }
            | Self::Research { presentation, .. }
            | Self::Simulate { presentation, .. }
            | Self::Verify { presentation, .. }
            | Self::Check { presentation, .. }
            | Self::Run { presentation, .. }
            | Self::Eval { presentation, .. }
            | Self::Inspect { presentation, .. } => Some(presentation),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Human,
    Json,
    Jsonl,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProgressMode {
    Auto,
    Always,
    Never,
}

#[derive(Args)]
pub struct Feedback {
    /// Control progress on stderr or in a JSON Lines report.
    #[arg(help_heading = "Display", long, value_enum, default_value_t = ProgressMode::Auto)]
    pub progress: ProgressMode,
    /// Omit progress and background context. Diagnostics remain visible.
    #[arg(help_heading = "Display", short, long, conflicts_with = "verbose")]
    pub quiet: bool,
    /// Show additional detail. Repeat for phase timings.
    #[arg(help_heading = "Display", short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,
}

#[derive(Args)]
pub struct Presentation {
    #[command(flatten)]
    pub dataset: crate::dataset::Options,
    /// Human report, one JSON document or a stream of JSON Lines events.
    #[arg(help_heading = "Display", long, value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,
    #[command(flatten)]
    pub feedback: Feedback,
    /// Keep full identifiers even in narrow reports.
    #[arg(help_heading = "Display", long)]
    pub full_names: bool,
    /// Layout width in terminal columns.
    #[arg(help_heading = "Display", long, value_parser = clap::value_parser!(u16).range(24..))]
    pub width: Option<u16>,
}

#[derive(Args)]
pub struct Input {
    /// Source file containing the declaration.
    pub file: PathBuf,
    /// Additional module. Repeat to load several dependencies.
    #[arg(long = "lib", value_name = "FILE")]
    pub libraries: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub name: String,
    pub value: String,
}

impl FromStr for Binding {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (name, value) = s
            .split_once('=')
            .filter(|(k, v)| !k.is_empty() && !v.is_empty() && !v.contains('='))
            .ok_or("expected NAME=VALUE")?;

        Ok(Self { name: name.to_owned(), value: value.to_owned() })
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn consistent_schema() {
        Cli::command().debug_assert()
    }
}

/// Common random addresses across policy arms.
#[derive(Args)]
pub struct Pairing {
    /// Seal both arms and the expected finding. Replay with compare FILE.mrb EXPERIMENT.
    #[arg(long, conflicts_with_all = ["name", "export", "destination"], value_name = "FILE.mrb")]
    pub bundle: Option<PathBuf>,
    /// Apply a named policy file to the baseline economy.
    #[arg(help_heading = "Paired simulation", long, value_name = "POLICY.json")]
    pub against: Option<PathBuf>,
    /// Baseline job. Defaults to the source file with extension .json.
    #[arg(help_heading = "Paired simulation", long, requires = "against")]
    pub manifest: Option<PathBuf>,
    #[command(flatten, next_help_heading = "Paired simulation")]
    pub horizon: horizon::Horizon,
    /// Consecutive pairs starting at the manifest replicate.
    #[arg(help_heading = "Paired simulation", long, conflicts_with = "name")]
    pub replicates: Option<std::num::NonZeroUsize>,
    /// Override the shared random seed for both arms.
    #[arg(help_heading = "Paired simulation", long, conflicts_with = "name")]
    pub seed: Option<u64>,
    /// Override the first replicate of both arms.
    #[arg(help_heading = "Paired simulation", long, conflicts_with = "name")]
    pub first_replicate: Option<u64>,
    /// Replace one role in both arms and compare its policy response.
    #[arg(help_heading = "Paired simulation", long, requires = "against", value_name = "ROLE=MODEL")]
    pub substitute: Option<String>,
    /// Baseline (absolute or percent) and response (absolute) limits. Repeat per metric.
    #[arg(help_heading = "Paired simulation", long, requires = "substitute", value_name = "METRIC=BASE,RESPONSE")]
    pub tolerance: Vec<String>,
    /// Show committed decision differences on the first pair and their sending routes.
    #[arg(help_heading = "Paired simulation", long, conflicts_with = "name")]
    pub explain: bool,
}

#[derive(Args, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyJob {
    /// Fit historical Gaussian log returns from a declared training partition.
    #[arg(
            long,
            group = "fitting",
            value_name = "SAMPLE.PARTITION.COLUMN",
            conflicts_with_all = ["branches", "resume", "save", "assumptions", "explain", "steps"],
        )]
    pub estimate: Option<String>,
    /// Minimize a named ScalarObjective over the selected training series.
    #[arg(long, requires = "estimate", conflicts_with = "score", value_name = "NAME")]
    pub objective: Option<String>,
    /// Score the frozen estimate on a named validation or holdout partition.
    #[arg(long, requires = "estimate", value_name = "PARTITION")]
    pub score: Option<String>,
    /// ForecastSchedule or WalkForward constant or zero-argument function. Defaults to schedule.
    #[arg(long, requires = "score")]
    pub schedule: Option<String>,
    /// Fit European pricing laws and score the withheld contracts.
    #[arg(
            long,
            group = "fitting",
            value_name = "SAMPLE.PARTITION",
            conflicts_with_all = ["branches", "assumptions", "explain", "steps"],
        )]
    pub calibrate: Option<String>,
    /// Use a synchronized ForwardStrip in place of the flat rate.
    #[arg(long, requires = "calibrate", value_name = "SAMPLE.PARTITION")]
    pub rates: Option<String>,
    /// Compare each fitted law against itself with Ho–Lee rate risk.
    #[arg(long, requires = "rates", value_name = "NAME")]
    pub rate_model: Option<String>,
    /// EuropeanTerms constant or zero-argument function. Defaults to terms.
    #[arg(long, requires = "calibrate")]
    pub terms: Option<String>,
    /// Paired paths per withheld contract and alternative.
    #[arg(long, requires = "calibrate", default_value_t = 8192, value_parser = clap::value_parser!(u64).range(2..=9007199254740992))]
    pub paths: u64,
    /// Seed for the paired terminal draws.
    #[arg(long, requires = "calibrate", default_value_t = 0)]
    pub seed: u64,
    /// Inclusive information cutoff in source ticks from the epoch. Defaults to the last sample tick.
    #[arg(long, value_name = "TICK", requires = "fitting")]
    pub as_of: Option<u64>,
    /// Maximum derivation steps. Exhaustion leaves a proof open.
    #[arg(long, default_value_t = std::num::NonZeroUsize::MAX, hide_default_value = true)]
    pub steps: std::num::NonZeroUsize,
    /// Branch visits per slice of a minimal support search.
    #[arg(long)]
    pub branches: Option<std::num::NonZeroUsize>,
}
