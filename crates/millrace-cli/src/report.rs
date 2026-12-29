//! Render one structured diagnostic stream as annotated source or JSON Lines.
use crate::command::{Cli, Colour, Format, ProgressMode};
use crate::driver::Problem;
use crate::presentation::{divider, layout_width};
use codespan_reporting::{
    diagnostic::{Diagnostic, Label, Severity},
    files::{Error, Files},
    term::{
        self, Styles, StylesWriter,
        termcolor::{ColorChoice, StandardStream},
    },
};
use millrace_diagnostics::{DiagnosticOutcome, Issue};
use millrace_frontend::Workspace;
use millrace_messages::{Label as Section, Locale, render};
use millrace_source::{SourceRevision, SourceSnapshot, SourceSpan};
use serde_json::json;
use std::{
    io::{self, IsTerminal, Write},
    ops::Range,
};

struct Sources<'a>(&'a Workspace);

impl Sources<'_> {
    fn snapshot(&self, id: SourceRevision) -> Result<&SourceSnapshot, Error> {
        self.0.source(id.file).filter(|s| s.revision() == id).ok_or(Error::FileMissing)
    }

    fn location(&self, span: SourceSpan) -> Result<serde_json::Value, Error> {
        let id = span.source();
        let location = Files::location(self, id, span.range().start)?;

        Ok(json!({
            "path": self.name(id)?,
            "revision": id.revision,
            "bytes": [span.range().start, span.range().end],
            "line": location.line_number,
            "column": location.column_number
        }))
    }
}

impl<'a> Files<'a> for Sources<'_> {
    type FileId = SourceRevision;
    type Name = &'a str;
    type Source = &'a str;

    fn name(&'a self, id: SourceRevision) -> Result<&'a str, Error> {
        Ok(self.snapshot(id)?.origin())
    }

    fn source(&'a self, id: SourceRevision) -> Result<&'a str, Error> {
        Ok(self.snapshot(id)?.text())
    }

    fn line_index(&'a self, id: SourceRevision, byte: usize) -> Result<usize, Error> {
        Ok(self.snapshot(id)?.line_starts().partition_point(|&b| b as usize <= byte) - 1)
    }

    fn line_range(&'a self, id: SourceRevision, line: usize) -> Result<Range<usize>, Error> {
        let doc = self.snapshot(id)?;
        let offsets = doc.line_starts();

        let &start = offsets
            .get(line)
            .ok_or(Error::LineTooLarge { given: line, max: offsets.len() - 1 })?;

        let end = offsets.get(line + 1).map_or(doc.text().len(), |v| *v as usize);

        Ok(start as usize..end)
    }
}

pub struct Renderer {
    pub locale: Locale,
    pub format: Format,
    pub color: Colour,
    pub stdout_colour: anstream::ColorChoice,
    guide: crate::navigation::Guide,
    colour: ColorChoice,
    section_width: Option<usize>,
}

impl Renderer {
    pub fn new(cli: &Cli) -> Self {
        let tag = cli
            .locale
            .clone()
            .or_else(|| {
                ["LC_ALL", "LC_MESSAGES", "LANG"]
                    .into_iter()
                    .filter_map(|k| std::env::var(k).ok())
                    .find(|s| !s.is_empty())
            })
            .unwrap_or_default();

        let colour = match cli.color {
            Colour::Always => ColorChoice::Always,
            Colour::Never => ColorChoice::Never,
            Colour::Auto if io::stderr().is_terminal() => ColorChoice::Auto,
            Colour::Auto => ColorChoice::Never,
        };

        let settings = cli.command.presentation();

        let visible = io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb")
            || cli
                .command
                .feedback()
                .is_some_and(|p| p.progress == ProgressMode::Always && !p.quiet);

        Self {
            guide: if cli.diagnostic_format == Format::Human {
                crate::navigation::Guide::new(&cli.command)
            } else {
                Default::default()
            },
            section_width: (cli.diagnostic_format == Format::Human && visible)
                .then(|| layout_width(settings.and_then(|p| p.width))),
            locale: Locale::select(&tag),
            format: cli.diagnostic_format,
            color: cli.color,
            stdout_colour: match cli.color {
                Colour::Auto => anstream::AutoStream::choice(&io::stdout()),
                mode => crate::presentation::choice(mode),
            },
            colour,
        }
    }

    pub fn emit(&self, w: &Workspace, p: &Problem) -> Result<(), Error> {
        let files = Sources(w);

        let mut previous = None;

        let mut emit = |issue: Option<&Issue>, code, primary, message| {
            let severity = Self::severity(issue);

            if let Some(width) = self.section_width
                && previous != Some(severity)
            {
                let key = match severity {
                    Severity::Warning => Section::Warnings,
                    Severity::Note => Section::Notes,
                    _ => Section::Errors,
                };

                // Codespan already leaves a blank line after each diagnostic.
                divider(self.color, width, &self.locale.label(key), previous.is_none())?;
                previous = Some(severity);
            }

            let related = issue.map_or(&[][..], |i| &*i.related);

            let note = (self.format == Format::Human)
                .then(|| self.guide.note(w, self.locale, p, issue))
                .flatten();

            self.issue(&files, DiagnosticView { code, primary, related, severity, message, note })
        };

        match p {
            Problem::Horizon(error) => {
                use crate::command::horizon::HorizonError;

                let message = match error {
                    HorizonError::Missing => self.locale.label(Section::MissingHorizon),
                    HorizonError::CalendarRequired => self.locale.label(Section::CalendarRequired),
                    HorizonError::OutsideCalendar => self.locale.label(Section::OutsideCalendar),
                    HorizonError::Misaligned(hz) => self.locale.misaligned_duration(*hz),
                    HorizonError::Overflow => self.locale.label(Section::HorizonOverflow),
                };

                emit(None, "MR-CLI004", None, message)
            }
            Problem::UnknownInspectionTarget(name) => {
                emit(None, "MR-CLI001", None, self.locale.unknown_inspection_target(name))
            }
            Problem::UnsupportedInspectionTarget { name, keyword, site } => emit(
                None,
                "MR-CLI002",
                Some(*site),
                self.locale.unsupported_inspection_target(name, keyword),
            ),
            Problem::StudyOutput => emit(None, "MR-CLI003", None, self.locale.label(Section::StudyOutput)),
            Problem::Publication { reports: bag, .. } | Problem::Reports(bag) => {
                for issue in bag.iter() {
                    emit(Some(issue), issue.kind.code(), Some(issue.span), render(issue, self.locale))?;
                }

                if let Problem::Publication { cause, .. } = p {
                    return self.emit(w, cause);
                }

                Ok(())
            }
            Problem::Io { path, error } => emit(None, "MR-IO001", None, format!("{} · {error}", path.display())),
            Problem::Output(e) => emit(None, "MR-IO001", None, e.to_string()),
        }
    }

    fn severity(issue: Option<&Issue>) -> Severity {
        match issue.map(|i| i.kind.outcome()) {
            Some(DiagnosticOutcome::Warning) => Severity::Warning,
            Some(DiagnosticOutcome::OpenObligation) => Severity::Note,
            _ => Severity::Error,
        }
    }

    fn issue(&self, files: &Sources<'_>, view: DiagnosticView<'_>) -> Result<(), Error> {
        let DiagnosticView { code, primary, related, severity, message, note } = view;

        match self.format {
            Format::Json => {
                let primary = primary.map(|span| files.location(span)).transpose()?;
                let notes = related.iter().map(|&s| files.location(s)).collect::<Result<Vec<_>, _>>()?;

                let level = match severity {
                    Severity::Note => "note",
                    Severity::Warning => "warning",
                    _ => "error",
                };

                writeln!(
                    io::stderr().lock(),
                    "{}",
                    json!({
                        "code": code,
                        "severity": level,
                        "message": message,
                        "primary": primary,
                        "related": notes
                    })
                )?;

                Ok(())
            }
            Format::Human => {
                let mut diagnostic = Diagnostic::new(severity).with_code(code).with_message(message);

                if let Some(span) = primary {
                    diagnostic = diagnostic.with_label(Label::primary(span.source(), span.range()));

                    for span in related {
                        diagnostic = diagnostic.with_label(Label::secondary(span.source(), span.range()))
                    }
                }

                if let Some(note) = note {
                    diagnostic = diagnostic.with_notes(vec![note]);
                }

                let stderr = StandardStream::stderr(self.colour);
                let styles = Styles::default();
                let mut writer = StylesWriter::new(stderr.lock(), &styles);

                term::emit_to_write_style(&mut writer, &term::Config::default(), files, &diagnostic)
            }
        }
    }
}

struct DiagnosticView<'a> {
    code: &'static str,
    primary: Option<SourceSpan>,
    related: &'a [SourceSpan],
    severity: Severity,
    message: String,
    note: Option<String>,
}
