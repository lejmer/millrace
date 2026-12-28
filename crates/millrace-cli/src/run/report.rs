use super::Target;
use crate::{
    command::{OutputFormat, Presentation},
    presentation::{layout::Layout, layout_width, machine::Stream, style::Palette, table},
    report::Renderer,
};
use millrace_frontend::Workspace;
use millrace_messages::{Label as L, Locale};
use millrace_source::SourceSpan;
use millrace_syntax::Kind;
use serde::Serialize;
use serde_json::json;
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

#[derive(Serialize)]
pub(super) struct Location<'a> {
    path: &'a str,
    line: usize,
    bytes: [usize; 2],
}

impl std::fmt::Display for Location<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", clean(self.path), self.line)
    }
}

pub struct Report<'a> {
    pub(super) options: &'a crate::dataset::Options,
    pub(super) tables: Option<Box<super::tables::Tables>>,
    pub(super) w: &'a Workspace,
    pub(super) layout: Layout,
    pub(super) locale: Locale,
    pub(super) quiet: bool,
    pub(super) verbose: bool,
    pub(super) after_preview: bool,
    pub(super) stream: Option<Stream>,
}

impl<'a> Report<'a> {
    pub fn new(w: &'a Workspace, settings: &'a Presentation, renderer: &Renderer) -> Self {
        Self {
            w,
            options: &settings.dataset,
            tables: None,
            layout: Layout {
                width: layout_width(settings.width),
                full_names: settings.full_names,
                paint: Palette(renderer.stdout_colour != anstream::ColorChoice::Never),
            },
            locale: renderer.locale,
            quiet: settings.feedback.quiet,
            verbose: settings.feedback.verbose > 0,
            after_preview: false,
            stream: (settings.format != OutputFormat::Human)
                .then(|| Stream::new(settings.format == OutputFormat::Jsonl)),
        }
    }

    pub(super) fn location(&self, site: SourceSpan) -> Location<'a> {
        Location::new(self.w, site)
    }

    pub(super) fn section(&self, out: &mut impl Write, label: L) -> io::Result<()> {
        writeln!(out, "\n  {}", self.layout.paint.header(self.locale.label(label)))
    }

    pub(super) fn fields(&self, out: &mut impl Write, rows: &[(L, String)]) -> io::Result<()> {
        self.layout.fields(out, self.locale, rows)
    }

    pub(super) fn begin(
        &mut self,
        out: &mut impl Write,
        command: &'static str,
        title: L,
        target: Target<'_>,
    ) -> crate::driver::Result<()> {
        self.begin_problem(out, command, title, target, None)
    }

    pub(super) fn begin_problem(
        &mut self,
        out: &mut impl Write,
        command: &'static str,
        title: L,
        target: Target<'_>,
        problem: Option<&str>,
    ) -> crate::driver::Result<()> {
        self.tables = super::tables::Tables::open(self.options, self.w, command, target, problem)?;
        self.begin_report(out, command, title, target, problem)?;

        Ok(())
    }

    fn begin_report(
        &self,
        out: &mut impl Write,
        command: &str,
        title: L,
        target: Target<'_>,
        problem: Option<&str>,
    ) -> io::Result<()> {
        let source = self.location(target.site);

        if let Some(stream) = &self.stream {
            let mut metadata = json!({"module":target.module,"name":target.name,"source":source});

            if let Some(method) = problem {
                metadata["problem"] = json!(method)
            }

            stream.begin(out, command, &metadata)
        } else if !self.quiet {
            let paint = self.layout.paint;

            write!(out, "{}  {}", paint.header(self.locale.label(title)), paint.name(target.name))?;

            if let Some(method) = problem {
                write!(out, "  {}  {}", paint.symbol("·"), paint.name(method))?
            }

            writeln!(out)?;

            if 7 + target.module.width() + source.to_string().width() <= self.layout.width {
                writeln!(
                    out,
                    "  {}  {}  {}",
                    paint.name(target.module),
                    paint.symbol("·"),
                    paint.value(source)
                )
            } else {
                writeln!(out, "  {}\n  {}", paint.name(target.module), paint.value(source))
            }
        } else {
            Ok(())
        }
    }

    pub fn checked(mut self, out: &mut impl Write, total: usize, warnings: usize, verifying: bool) -> io::Result<()> {
        let index = self.w.index(&|| false).unwrap();
        let paint = self.layout.paint;
        let mut rows = vec![];
        let mut stream = self.stream.take();

        if let Some(s) = &stream {
            s.begin(
                out,
                if verifying {
                    "verify"
                } else {
                    "check"
                },
                &json!({"files":total}),
            )?;
        } else {
            writeln!(
                out,
                "{}",
                paint.header(self.locale.label(if verifying {
                    L::Verified
                } else {
                    L::Checked
                }))
            )?;

            if self.quiet {
                return Ok(());
            }

            writeln!(out)?;

            self.fields(
                out,
                &[
                    (L::Files, total.to_string()),
                    (L::Warnings, warnings.to_string()),
                ],
            )?;
        }

        for (id, file) in self.w.authored_files() {
            let module = index.module_for(id).expect("indexed file");

            let (mut models, mut functions, mut studies) = (0usize, 0usize, 0usize);

            for item in index.tree(module).unwrap().roots().flat_map(|r| r.parts()) {
                match item.kind() {
                    Kind::Model | Kind::Mechanism => models += 1,
                    Kind::Function | Kind::Predicate => functions += 1,
                    Kind::Experiment | Kind::Query | Kind::Hypothesis => studies += 1,
                    _ => {}
                }
            }

            if let Some(s) = &mut stream {
                s.emit(
                    out,
                    json!({
                        "kind":"module", "name":module, "path":file.origin(),
                        "models":models, "functions":functions, "studies":studies
                    }),
                )?;
            } else {
                let mut row = vec![
                    module.to_owned(),
                    models.to_string(),
                    functions.to_string(),
                    studies.to_string(),
                ];

                if self.verbose {
                    row.push(clean(file.origin()));
                }

                rows.push(row);
            }
        }

        if let Some(s) = stream {
            s.finish(out, json!({"files":total,"warnings":warnings}))
        } else {
            let names = self.layout.names(rows.iter().map(|r| r[0].clone()), 4);

            for (row, name) in rows.iter_mut().zip(names.labels) {
                row[0] = name;
            }

            let mut labels = vec![L::Modules, L::Models, L::Functions, L::Studies];

            if self.verbose {
                labels.push(L::Source);
            }

            writeln!(out)?;

            table::write(
                out,
                self.layout,
                &labels.into_iter().map(|l| self.locale.label(l)).collect::<Vec<_>>(),
                &rows,
            )?;

            if !verifying {
                crate::navigation::next(self.w, out, self.layout, self.locale, self.verbose)?;
            }

            Ok(())
        }
    }
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

impl<'a> Location<'a> {
    pub(super) fn new(w: &'a Workspace, site: SourceSpan) -> Location<'a> {
        let file = w.source(site.source().file).expect("workspace source");
        let range = site.range();

        Location {
            path: file.origin(),
            line: file.line_starts().partition_point(|&b| b as usize <= range.start),
            bytes: [range.start, range.end],
        }
    }
}
