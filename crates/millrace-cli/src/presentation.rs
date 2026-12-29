//! Shared one-shot output policy. Human progress and diagnostics belong to
//! stderr. JSON Lines clients receive typed events on the result channel.
use crate::command::{Colour, Feedback, Format, OutputFormat, Presentation, ProgressMode};
use indicatif::{ProgressBar, ProgressStyle};
use millrace_messages::{Label, Locale};
use serde::Serialize;
use std::io::{self, IsTerminal, Seek, Write};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

pub use millrace_protocol::workflow::{Count, Phase, VERSION};
use millrace_protocol::workflow::{Event, Frame};

pub mod data;
pub mod findings;
pub mod layout;
pub mod machine;
pub mod quantity;
pub mod style;
pub mod table;

const REFRESH: Duration = Duration::from_millis(100);
const DELAY: Duration = Duration::from_millis(250);

pub fn layout_width(width: Option<u16>) -> usize {
    width
        .or_else(|| terminal_size::terminal_size().map(|s| s.0.0))
        .unwrap_or(100)
        .into()
}

/// Section boundaries belong to the terminal, keeping redirected results clean.
pub fn divider(colour: Colour, width: usize, title: &str, leading_blank: bool) -> io::Result<()> {
    let mut err = anstream::AutoStream::new(io::stderr().lock(), choice(colour));
    let paint = style::Palette(err.current_choice() != anstream::ColorChoice::Never);
    let tail = width.min(80).saturating_sub(title.width() + 4);

    if leading_blank {
        writeln!(err)?;
    }

    writeln!(
        err,
        "{} {} {}\n",
        paint.symbol("──"),
        paint.header(title),
        paint.symbol("─".repeat(tail))
    )
}

pub fn choice(colour: Colour) -> anstream::ColorChoice {
    match colour {
        Colour::Never => anstream::ColorChoice::Never,
        Colour::Always => anstream::ColorChoice::AlwaysAnsi,
        Colour::Auto => anstream::ColorChoice::Auto,
    }
}

pub fn line(out: &mut impl Write, event: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, event)?;
    out.write_all(b"\n")?;

    out.flush()
}

trait PhaseLabel {
    fn label(self) -> Label;
}

impl PhaseLabel for Phase {
    fn label(self) -> Label {
        match self {
            Self::Formatting => Label::Formatting,
            Self::Packaging => Label::Packaging,
            Self::Generating => Label::Generating,
            Self::Verifying => Label::Verifying,
            Self::Compiling => Label::Compiling,
            Self::Checking => Label::Checking,
            Self::Evaluating => Label::Evaluating,
            Self::Inspecting => Label::Inspecting,
            Self::Binding => Label::Binding,
            Self::Preparing => Label::Preparing,
            Self::Running => Label::Running,
            Self::Deriving => Label::Deriving,
            Self::Searching => Label::Searching,
            Self::Testing => Label::Testing,
            Self::Comparing => Label::Comparing,
            Self::Restoring => Label::Restoring,
            Self::Saving => Label::Saving,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Destination {
    Silent,
    Terminal,
    DiagnosticJson,
    Stream,
}

pub struct Monitor {
    start: Instant,
    last: Instant,
    phase: Option<(Phase, Instant)>,
    destination: Destination,
    locale: Locale,
    colour: Colour,
    verbosity: u8,
    interactive: bool,
    spinner: Option<ProgressBar>,
    json_lines: bool,
    report_width: Option<usize>,
    dataset: Option<DatasetNotice>,
}

struct DatasetNotice {
    receipt: crate::dataset::Receipt,
    paint: style::Palette,
    diagnostic: Format,
}

impl Monitor {
    pub fn new(settings: &Presentation, renderer: &crate::report::Renderer) -> Self {
        let mut monitor = Self::configure(
            &settings.feedback,
            Some(settings.format),
            settings.width,
            renderer.locale,
            renderer.color,
            renderer.format,
        );

        if settings.format == OutputFormat::Human
            && let Some(receipt) = settings.dataset.receipt()
        {
            monitor.dataset = Some(DatasetNotice {
                receipt,
                paint: style::Palette(renderer.stdout_colour != anstream::ColorChoice::Never),
                diagnostic: renderer.format,
            });
        }

        monitor
    }

    /// Source and package workflows have no report channel. Never spool,
    /// decorate or emit workflow frames on the artifact stream.
    pub fn artifact(feedback: &Feedback, locale: Locale, colour: Colour, diagnostic: Format) -> Self {
        Self::configure(feedback, None, None, locale, colour, diagnostic)
    }

    fn configure(
        settings: &Feedback,
        format: Option<OutputFormat>,
        width: Option<u16>,
        locale: Locale,
        colour: Colour,
        diagnostic: Format,
    ) -> Self {
        let tty = io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb");

        let destination = if settings.quiet || settings.progress == ProgressMode::Never {
            Destination::Silent
        } else if format == Some(OutputFormat::Jsonl) {
            Destination::Stream
        } else if settings.progress == ProgressMode::Auto
            && (!tty || diagnostic == Format::Json || format.is_some_and(|v| v != OutputFormat::Human))
        {
            Destination::Silent
        } else if diagnostic == Format::Json {
            Destination::DiagnosticJson
        } else {
            Destination::Terminal
        };

        let start = Instant::now();

        Self {
            start,
            last: start,
            phase: None,
            destination,
            locale,
            colour,
            verbosity: settings.verbose,
            interactive: tty && colour != Colour::Never,
            spinner: None,
            dataset: None,
            json_lines: format == Some(OutputFormat::Jsonl),
            report_width: (destination == Destination::Terminal
                && format == Some(OutputFormat::Human)
                && (io::stdout().is_terminal() || settings.progress == ProgressMode::Always))
                .then(|| layout_width(width)),
        }
    }

    fn emit(&self, out: &mut impl Write, payload: Event<'_>) -> io::Result<()> {
        let frame = Frame { v: VERSION, payload };

        if self.json_lines {
            line(out, &frame)
        } else if self.destination == Destination::DiagnosticJson {
            line(&mut io::stderr().lock(), &frame)
        } else {
            Ok(())
        }
    }

    pub fn start(&self, out: &mut impl Write, command: &str, name: &str) -> io::Result<()> {
        self.emit(out, Event::Started { command, name })
    }

    fn clear(&mut self) -> io::Result<()> {
        if let Some(bar) = self.spinner.take() {
            bar.finish_and_clear();
        }

        if self.verbosity >= 2
            && self.destination == Destination::Terminal
            && let Some((_, since)) = self.phase.take()
        {
            writeln!(
                io::stderr().lock(),
                "                ↳ {:.3} ms",
                since.elapsed().as_secs_f64() * 1000.0
            )?;
        }

        Ok(())
    }

    pub fn phase(&mut self, out: &mut impl Write, phase: Phase, subject: &str) -> io::Result<()> {
        if self.destination == Destination::Silent || matches!(phase, Phase::Binding) && self.verbosity == 0 {
            return Ok(());
        }

        self.clear()?;
        self.last = Instant::now();
        self.phase = Some((phase, self.last));

        if self.destination == Destination::Terminal {
            let action = self.locale.label(phase.label());
            let mut err = anstream::AutoStream::new(io::stderr().lock(), choice(self.colour));

            writeln!(
                err,
                "\x1b[1;36m{action:>14}\x1b[0m  {}",
                subject.chars().filter(|c| !c.is_control()).collect::<String>()
            )?;
        }

        self.emit(out, Event::Phase { phase, subject })
    }

    pub fn update(&mut self, out: &mut impl Write, count: Count) -> io::Result<()> {
        self.update_at(out, count, Instant::now())
    }

    fn update_at(&mut self, out: &mut impl Write, count: Count, now: Instant) -> io::Result<()> {
        let Some((phase, since)) = self.phase else {
            return Ok(());
        };

        if now.duration_since(self.last) < REFRESH || now.duration_since(since) < DELAY {
            return Ok(());
        }

        self.last = now;

        if self.destination == Destination::Terminal {
            let text = match count {
                Count::Simulation { tick, through, transitions } => format!(
                    "{}  {tick} / {through}  ·  {}  {transitions}",
                    self.locale.label(Label::Tick),
                    self.locale.label(Label::Transitions)
                ),
                Count::Files { completed, total } => {
                    format!("{}  {completed} / {total}", self.locale.label(Label::Files))
                }
                Count::Cases { completed, total } => format!(
                    "{}  {completed}{}",
                    self.locale.label(Label::Cases),
                    total.map_or(String::new(), |n| format!(" / {n}"))
                ),
                Count::Branches { visited, supports } => format!(
                    "{visited} {} · {supports} {}",
                    self.locale.label(Label::Branches),
                    self.locale.label(Label::Supports)
                ),
            };

            if self.interactive {
                let bar = self.spinner.get_or_insert_with(|| {
                    ProgressBar::new_spinner().with_style(
                        ProgressStyle::with_template("                {spinner} {msg} · {elapsed_precise}")
                            .expect("fixed template"),
                    )
                });

                bar.set_message(text);
                bar.tick();
            } else {
                writeln!(io::stderr().lock(), "                {text}")?;
            }
        }

        self.emit(out, Event::Progress { phase, count })
    }

    pub fn suggest(&self, command: &str, path: &std::path::Path) -> io::Result<()> {
        if self.destination == Destination::Terminal {
            let label = self.locale.label(Label::TryNext);
            let mut err = anstream::AutoStream::new(io::stderr().lock(), choice(self.colour));

            if let Some(file) = path.to_str().and_then(crate::navigation::argument) {
                writeln!(err, "\n\x1b[1;36m{label:>14}\x1b[0m  millrace {command} {file}")?;
            } else {
                writeln!(err, "\n\x1b[1;36m{label:>14}\x1b[0m  millrace help {command}")?;
            }
        }

        Ok(())
    }

    pub fn pause(&mut self) {
        if let Some(bar) = self.spinner.take() {
            bar.finish_and_clear();
        }
    }

    /// Only a human report sharing the progress display needs to wait.
    /// Spool large reports so even an exhaustive search has bounded RAM overhead.
    pub fn run<T, E: From<io::Error>>(
        &mut self,
        out: &mut impl Write,
        execute: impl FnOnce(&mut Self, &mut dyn Write) -> Result<T, E>,
    ) -> Result<T, E> {
        let execute = |monitor: &mut Self, out: &mut dyn Write| {
            let result = execute(monitor, out);

            if let Some(notice) = &monitor.dataset
                && let Some(path) = notice.receipt.path()
            {
                let path = findings::clean(&path.to_string_lossy());
                let label = monitor.locale.label(Label::Dataset);

                if result.is_ok() {
                    writeln!(out, "\n  {}\n    {}", notice.paint.header(label), notice.paint.value(path))?;
                } else if notice.diagnostic == Format::Human {
                    // A failed check can still publish its diagnostic tables.
                    writeln!(io::stderr().lock(), "{label}  {path}")?;
                }
            }

            result
        };

        let Some(width) = self.report_width else {
            let result = execute(self, out);

            out.flush()?;
            self.finish(out, result.is_ok())?;

            return result;
        };

        let mut stage = io::BufWriter::new(tempfile::spooled_tempfile(64 * 1024));

        let result = execute(self, &mut stage).and_then(|value| {
            stage.flush()?;
            stage.get_mut().rewind()?;

            Ok(value)
        });

        self.finish(out, result.is_ok())?;

        let value = result?;

        divider(self.colour, width, &self.locale.label(Label::Report), true)?;
        io::copy(stage.get_mut(), out)?;
        out.flush()?;

        Ok(value)
    }

    fn finish(&mut self, out: &mut impl Write, success: bool) -> io::Result<()> {
        self.clear()?;

        let elapsed = self.start.elapsed();

        if self.destination == Destination::Terminal {
            let (style, key) = if success {
                (32, Label::Finished)
            } else {
                (31, Label::Failed)
            };

            let action = self.locale.label(key);
            let mut err = anstream::AutoStream::new(io::stderr().lock(), choice(self.colour));

            writeln!(
                err,
                "\x1b[1;{style}m{action:>14}\x1b[0m  {:.2} ms",
                elapsed.as_secs_f64() * 1000.0
            )?;
        }

        self.emit(out, Event::Finished { success, elapsed_ns: elapsed.as_nanos() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_delayed_and_throttled() {
        let options = Presentation {
            dataset: crate::dataset::Options::default(),
            format: OutputFormat::Jsonl,
            feedback: Feedback {
                progress: ProgressMode::Auto,
                quiet: false,
                verbose: 0,
            },
            width: None,
            full_names: false,
        };

        let mut monitor = Monitor::configure(
            &options.feedback,
            Some(options.format),
            options.width,
            Locale::default(),
            Colour::Never,
            Format::Json,
        );

        let mut out = Vec::new();
        let count = Count::Cases { completed: 256, total: Some(1024) };

        monitor.phase(&mut out, Phase::Running, "Run").unwrap();
        out.clear();

        let started = monitor.last;

        monitor.update_at(&mut out, count, started + REFRESH).unwrap();
        assert!(out.is_empty());

        monitor.update_at(&mut out, count, started + DELAY).unwrap();
        monitor.update_at(&mut out, count, started + DELAY + REFRESH / 2).unwrap();

        let frame: serde_json::Value = serde_json::from_slice(&out).unwrap();

        assert_eq!(
            frame,
            serde_json::json!({"v":1,"event":"progress","phase":"running","unit":"cases","completed":256,"total":1024})
        );
    }
}
