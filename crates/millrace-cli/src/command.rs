use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::str::FromStr;

/// Check, inspect and execute Millrace Edition 1 programs.
#[derive(Parser)]
#[command(name = "millrace", version, arg_required_else_help = true)]
pub struct Cli {
    /// Diagnostic output on stderr.
    #[arg(long, global=true, value_enum,default_value_t=Format::Human)]
    pub diagnostic_format: Format,
    /// Control terminal colours.
    #[arg(long, global=true, value_enum,default_value_t=Colour::Auto)]
    pub color: Colour,
    /// Report and diagnostic language, e.g. en or sv. Defaults to the process locale.
    #[arg(long, global = true, value_name = "TAG")]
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
    /// Serve one private Host v1 JSON Lines pipe. Keep the bootstrap response secret.
    Host {
        /// Exclusive replay journal for durable sessions.
        #[arg(long)]
        store: Option<PathBuf>,
        #[arg(long,default_value_t=64<<20)]
        audit_bytes: usize,
        /// Aggregate host admission budget in bytes.
        #[arg(long, default_value_t=1<<30)]
        memory_bytes: usize,
        /// Maximum unconsumed evidence records per reader before resync.
        #[arg(long, default_value_t = 256)]
        lag: usize,
    },
    /// Compare study revisions or run paired simulations with --against.
    Compare {
        #[command(flatten)]
        presentation: Presentation,
        left: PathBuf,
        #[arg(required_unless_present = "against", conflicts_with = "against")]
        right: Option<PathBuf>,
        #[arg(required_unless_present = "against", conflicts_with = "against")]
        name: Option<String>,
        #[command(flatten)]
        pairing: Pairing,
        #[arg(long, default_value = "1024", conflicts_with = "against")]
        steps: std::num::NonZeroUsize,
        /// Publish the versioned report exclusively instead of writing to stdout.
        #[arg(long, conflicts_with = "format")]
        export: Option<PathBuf>,
    },
    /// Discover a threshold, replay its hypotheses and evaluate a pinned vintage.
    Research {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// Defaults to the input file with its extension changed to .json.
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Create a new editable module when a mechanism is reproduced.
        #[arg(long)]
        emit: Option<PathBuf>,
        /// List effective code and data assumptions matching a substring.
        #[arg(long,conflicts_with="emit",num_args=0..=1,default_missing_value="")]
        assumptions: Option<String>,
    },
    /// Simulate a pinned scenario. Use -v for the full retained trace.
    Simulate {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        /// Defaults to the input file with its extension changed to .json.
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Inclusive economic tick.
        #[arg(long)]
        through: u64,
        /// Pause immediately after an existing batch without changing the integration horizon.
        #[arg(long,requires="save",value_names=["TICK","BATCH"],num_args=2)]
        pause_after: Vec<u64>,
        #[arg(long)]
        resume: Option<PathBuf>,
        /// Store settled trades in a new directory (reuse it with --resume). Requires trace=false.
        #[arg(long, value_name = "DIR")]
        trade_archive: Option<PathBuf>,
        /// Write a new checkpoint exclusively.
        #[arg(long)]
        save: Option<PathBuf>,
    },
    /// Run a named experiment, query or hypothesis.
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
        /// Maximum derivation steps. Exhaustion leaves a proof open.
        #[arg(long, default_value = "1024")]
        steps: std::num::NonZeroUsize,
        /// Branch visits per slice of a minimal support search.
        #[arg(long)]
        branches: Option<std::num::NonZeroUsize>,
        /// Resume a trusted support frontier from the same sources.
        #[arg(long)]
        resume: Option<PathBuf>,
        /// Save the support frontier to a new file.
        #[arg(long)]
        save: Option<PathBuf>,
    },
    /// Evaluate a constant or zero-argument function.
    Eval {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        input: Input,
        name: String,
        /// Show solve method, effective rank and squared residuals in column order.
        #[arg(long)]
        evidence: bool,
    },
    /// Resolve imports, validate functions and check model outputs.
    Check {
        #[command(flatten)]
        presentation: Presentation,
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
    },
    /// Print the reindented source to stdout.
    Fmt {
        file: PathBuf,
    },
    /// Generate a module containing just the selected study and its background.
    Emit {
        #[command(flatten)]
        input: Input,
        name: String,
        /// Create a new file exclusively. Defaults to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Bundle canonical sources without overwriting an existing file.
    Package {
        #[command(flatten)]
        input: Input,
        destination: PathBuf,
    },
    /// Verify a source package and check its models.
    Verify {
        package: PathBuf,
    },
    /// Inspect the interface and portable execution plan.
    Inspect {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        selection: Selection,
    },
    /// Run a model. Use storage units, fractions or JSON arrays. Complex values are [real,imag].
    Run {
        #[command(flatten)]
        presentation: Presentation,
        #[command(flatten)]
        selection: Selection,
        #[arg(value_name = "NAME=VALUE")]
        bindings: Vec<Binding>,
        /// Show solve method, effective rank and squared residuals in column order.
        #[arg(long)]
        evidence: bool,
    },
}

impl Command {
    pub fn presentation(&self) -> Option<&Presentation> {
        match self {
            Self::Study { presentation, .. }
            | Self::Compare { presentation, .. }
            | Self::Research { presentation, .. }
            | Self::Simulate { presentation, .. }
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
pub struct Presentation {
    #[command(flatten)]
    pub dataset: crate::dataset::Options,
    /// Human report, one JSON document or a stream of JSON Lines events.
    #[arg(long,value_enum,default_value_t=OutputFormat::Human)]
    pub format: OutputFormat,
    /// Progress on stderr, or in-band for JSON Lines.
    #[arg(long,value_enum,default_value_t=ProgressMode::Auto)]
    pub progress: ProgressMode,
    /// Omit progress and background context. Diagnostics remain visible.
    #[arg(short, long, conflicts_with = "verbose")]
    pub quiet: bool,
    /// Show additional detail. Repeat for phase timings.
    #[arg(short,long,action=clap::ArgAction::Count)]
    pub verbose: u8,
    /// Keep full identifiers even in narrow reports.
    #[arg(long)]
    pub full_names: bool,
    /// Layout width in terminal columns.
    #[arg(long,value_parser=clap::value_parser!(u16).range(24..))]
    pub width: Option<u16>,
}

#[derive(Args)]
pub struct Input {
    /// Entry module.
    pub file: PathBuf,
    /// Additional module. Repeat to load several dependencies.
    #[arg(long = "lib", value_name = "FILE")]
    pub libraries: Vec<PathBuf>,
}

#[derive(Args)]
pub struct Selection {
    #[command(flatten)]
    pub input: Input,
    /// Name in the entry module.
    pub model: String,
    /// Select one output and its obligations.
    #[arg(long = "out", value_name = "NAME")]
    pub output: Option<String>,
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
    /// Apply a named policy file to the baseline economy.
    #[arg(long, value_name = "POLICY.json")]
    pub against: Option<PathBuf>,
    /// Baseline job. Defaults to the source file with extension .json.
    #[arg(long, requires = "against")]
    pub manifest: Option<PathBuf>,
    /// Inclusive final tick. Defaults to one complete period.
    #[arg(long, requires = "against")]
    pub through: Option<u64>,
    /// Consecutive pairs starting at the manifest replicate.
    #[arg(long, requires = "against", default_value = "1")]
    pub replicates: std::num::NonZeroUsize,
    /// Override the first replicate of both arms.
    #[arg(long, requires = "against")]
    pub first_replicate: Option<u64>,
    /// Replace one role in both arms and compare its policy response.
    #[arg(long, requires = "against", value_name = "ROLE=MODEL")]
    pub substitute: Option<String>,
    /// Baseline (absolute or percent) and response (absolute) limits. Repeat per metric.
    #[arg(long, requires = "substitute", value_name = "METRIC=BASE,RESPONSE")]
    pub tolerance: Vec<String>,
    /// Show committed decision differences on the first pair and their sending routes.
    #[arg(long, requires = "against")]
    pub explain: bool,
}
