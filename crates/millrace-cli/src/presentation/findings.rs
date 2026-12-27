//! Terminal and structured views of one completed research result.
use super::{VERSION, layout::Layout, layout_width, line, style::Palette, table};
use crate::{
    command::{OutputFormat, Presentation},
    report::Renderer,
};
use millrace_messages::{Label, Locale};
use serde::Serialize;
use std::io::{self, Write};

pub fn clean(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect()
}

pub struct Report<'a> {
    pub layout: Layout,
    pub locale: Locale,
    pub options: &'a Presentation,
}

impl<'a> Report<'a> {
    pub fn new(options: &'a Presentation, renderer: &Renderer) -> Self {
        Self {
            locale: renderer.locale,
            options,
            layout: Layout {
                width: layout_width(options.width),
                full_names: options.full_names,
                paint: Palette(renderer.stdout_colour != anstream::ColorChoice::Never),
            },
        }
    }

    pub fn render(
        &self,
        out: &mut impl Write,
        result: &impl Serialize,
        human: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        match self.options.format {
            OutputFormat::Human => human(out),
            OutputFormat::Json => line(out, result),
            OutputFormat::Jsonl => {
                #[derive(Serialize)]
                struct Row<T> {
                    v: u32,
                    event: &'static str,
                    summary: T,
                }

                line(out, &Row { v: VERSION, event: "summary", summary: result })
            }
        }
    }

    pub fn label(&self, key: Label) -> String {
        self.locale.label(key)
    }

    pub fn title(&self, out: &mut impl Write, kind: Label, name: &str, status: Label) -> io::Result<()> {
        let p = self.layout.paint;

        writeln!(
            out,
            "{}  {}  {}  {}",
            p.header(self.label(kind)),
            p.name(clean(name)),
            p.symbol("·"),
            p.finding(self.label(status))
        )
    }

    pub fn section(&self, out: &mut impl Write, key: Label) -> io::Result<()> {
        writeln!(out, "\n  {}", self.layout.paint.header(self.label(key)))
    }

    pub fn fields(&self, out: &mut impl Write, rows: &[(Label, String)]) -> io::Result<()> {
        self.layout.fields(out, self.locale, rows)
    }

    pub fn verdict(&self, out: &mut impl Write, passed: Option<bool>, key: Label) -> io::Result<()> {
        writeln!(out, "    {}", self.layout.paint.verdict(passed, self.label(key)))
    }

    pub fn table(&self, out: &mut impl Write, keys: &[Label], rows: &[Vec<String>]) -> io::Result<()> {
        let headers: Vec<_> = keys.iter().map(|&l| self.label(l)).collect();

        table::write(out, self.layout, &headers, rows)
    }
}
