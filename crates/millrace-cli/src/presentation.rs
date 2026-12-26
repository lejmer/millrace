//! Shared one-shot output policy. Human progress and diagnostics belong to
//! stderr. JSON Lines clients receive typed events on the result channel.
use crate::command::{Colour, Format, OutputFormat, Presentation, ProgressMode};
use indicatif::{ProgressBar, ProgressStyle};
use millrace_messages::{Label, Locale};
use serde::Serialize;
use std::io::{self, IsTerminal, Write};
use std::time::{Duration, Instant};

pub use millrace_protocol::workflow::{Count, Phase, VERSION};
use millrace_protocol::workflow::{Event, Frame};

const REFRESH: Duration = Duration::from_millis(100);
const DELAY: Duration = Duration::from_millis(250);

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
            Self::Compiling => Label::Compiling,
            Self::Binding => Label::Binding,
            Self::Preparing => Label::Preparing,
            Self::Running => Label::Running,
            Self::Deriving => Label::Deriving,
            Self::Searching => Label::Searching,
            Self::Restoring => Label::Restoring,
            Self::Saving => Label::Saving,
        }
    }
}

#[derive(PartialEq)]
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
}

impl Monitor {
    pub fn new(settings: &Presentation, locale: Locale, colour: Colour, diagnostic: Format) -> Self {
        let tty = io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb");

        let destination = if settings.quiet || settings.progress == ProgressMode::Never {
            Destination::Silent
        } else if settings.format == OutputFormat::Jsonl {
            Destination::Stream
        } else if settings.progress == ProgressMode::Auto
            && (!tty || diagnostic == Format::Json || settings.format != OutputFormat::Human)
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
            json_lines: settings.format == OutputFormat::Jsonl,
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

    pub fn pause(&mut self) {
        if let Some(bar) = self.spinner.take() {
            bar.finish_and_clear();
        }
    }

    pub fn finish(&mut self, out: &mut impl Write, success: bool) -> io::Result<()> {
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
            format: OutputFormat::Jsonl,
            progress: ProgressMode::Auto,
            quiet: false,
            verbose: 0,
            width: None,
        };

        let mut monitor = Monitor::new(&options, Locale::default(), Colour::Never, Format::Json);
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
