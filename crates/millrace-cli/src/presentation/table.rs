//! Layout of named results shared by reports and stacked narrow displays.
use super::{layout::Layout, style::Palette};
use std::{
    fmt::{self, Display},
    io::{self, Write},
};
use unicode_width::UnicodeWidthStr;

struct Cell<'a>(&'a str, Palette);

impl Display for Cell<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == "—" {
            self.1.symbol(self.0).fmt(f)
        } else if let Some((a, b)) = self.0.split_once(" @ ") {
            write!(f, "{} {} {}", self.1.value(a), self.1.symbol("@"), self.1.value(b))
        } else if let Some((a, b)) = self.0.split_once(" / ") {
            write!(f, "{} {} {}", self.1.value(a), self.1.symbol("/"), self.1.value(b))
        } else if let Some((a, b)) = self.0.split_once(" → ") {
            self.1.change(a, b).fmt(f)
        } else {
            self.1.value(self.0).fmt(f)
        }
    }
}

/// Align the decimal points of exact decimals and the implied points of
/// integers. Keep unit suffixes intact. Other content is right aligned.
fn decimal(text: &str) -> Option<usize> {
    let number = text.split_ascii_whitespace().next()?;

    let (whole, frac) = number.split_once('.').unwrap_or((number, ""));

    let digits = whole.strip_prefix(['+', '-']).unwrap_or(whole);

    (!digits.is_empty() && digits.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())).then_some(whole.len())
}

struct Column {
    width: usize,
    before: usize,
    after: usize,
}

impl Column {
    fn include(&mut self, cell: &str) {
        let width = cell.width();

        if let Some(at) = decimal(cell) {
            self.before = self.before.max(at);
            self.after = self.after.max(width - at);
        }

        self.width = self.width.max(width).max(self.before + self.after);
    }
}

pub fn write(out: &mut impl Write, layout: Layout, headers: &[String], rows: &[Vec<String>]) -> io::Result<()> {
    render(out, layout, headers, rows, false)
}

/// Consecutive tables under one heading. Only a subsequent page needs a gap.
pub struct Pages<'a> {
    layout: Layout,
    headers: &'a [String],
    descriptions: bool,
    started: bool,
}

impl<'a> Pages<'a> {
    pub fn new(layout: Layout, headers: &'a [String]) -> Self {
        Self {
            layout,
            headers,
            descriptions: false,
            started: false,
        }
    }

    /// Activity descriptions read from the left. Keep numerical columns aligned.
    pub fn with_descriptions(mut self) -> Self {
        self.descriptions = true;

        self
    }

    pub fn write(&mut self, out: &mut impl Write, rows: &[Vec<String>]) -> io::Result<()> {
        if rows.is_empty() {
            return Ok(());
        }

        if self.started {
            writeln!(out)?;
        }

        self.started = true;

        render(out, self.layout, self.headers, rows, self.descriptions)
    }
}

fn render(
    out: &mut impl Write,
    layout: Layout,
    headers: &[String],
    rows: &[Vec<String>],
    descriptions: bool,
) -> io::Result<()> {
    let mut columns: Vec<_> = headers
        .iter()
        .map(|s| Column { width: s.width(), before: 0, after: 0 })
        .collect();

    for row in rows {
        columns[0].width = columns[0].width.max(row[0].width());

        for (column, cell) in columns.iter_mut().zip(row).skip(1) {
            column.include(cell);
        }
    }

    let total = columns.iter().map(|column| column.width).sum::<usize>() + 2 * (headers.len() - 1);

    if total + 4 > layout.width {
        let widest = headers[1..].iter().map(|s| s.width()).max().unwrap_or_default();

        for row in rows {
            writeln!(out, "    {}", layout.paint.name(&row[0]))?;

            for (key, cell) in headers.iter().zip(row).skip(1) {
                write!(out, "      {}", layout.paint.header(key))?;
                layout.gap(out, 6, key.width(), widest, cell.width())?;
                writeln!(out, "{}", Cell(cell, layout.paint))?;
            }
        }

        return Ok(());
    }

    for (index, row) in std::iter::once(headers).chain(rows.iter().map(Vec::as_slice)).enumerate() {
        write!(out, "    ")?;

        for (i, (cell, column)) in row.iter().zip(&columns).enumerate() {
            let pad = column.width - cell.width();

            if i == 0 {
                if index == 0 {
                    write!(out, "{}", layout.paint.header(cell))?;
                } else {
                    write!(out, "{}", layout.paint.name(cell))?;
                }

                write!(out, "{:pad$}", "")?;
            } else if descriptions && i + 1 == row.len() {
                if index == 0 {
                    write!(out, "  {}", layout.paint.header(cell))?;
                } else {
                    write!(out, "  {}", Cell(cell, layout.paint))?;
                }
            } else if index == 0 {
                write!(out, "  {:pad$}{}", "", layout.paint.header(cell))?;
            } else {
                let right = decimal(cell).map_or(0, |at| column.after - (cell.width() - at));

                write!(out, "  {:left$}{}", "", Cell(cell, layout.paint), left = pad - right)?;

                if i + 1 < row.len() {
                    write!(out, "{:right$}", "")?;
                }
            }
        }

        writeln!(out)?;

        if index == 0 {
            writeln!(out, "    {}", layout.paint.symbol("─".repeat(total)))?;
        }
    }

    Ok(())
}
