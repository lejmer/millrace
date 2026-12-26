use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

pub(super) fn write(out: &mut impl Write, width: usize, headers: &[String], rows: &[Vec<String>]) -> io::Result<()> {
    let mut widths: Vec<_> = headers.iter().map(|s| s.width()).collect();

    for row in rows {
        for (size, cell) in widths.iter_mut().zip(row) {
            *size = (*size).max(cell.width());
        }
    }

    let columns = widths.iter().sum::<usize>() + 2 * (headers.len() - 1);

    if columns + 4 > width {
        for row in rows {
            writeln!(out, "    {}", row[0])?;

            for (key, value) in headers.iter().zip(row).skip(1) {
                if key.width() + value.width() + 8 > width {
                    writeln!(out, "      {key}\n        {value}")?;
                } else {
                    writeln!(out, "      {key}  {value}")?;
                }
            }
        }

        return Ok(());
    }

    for (index, row) in std::iter::once(headers).chain(rows.iter().map(Vec::as_slice)).enumerate() {
        write!(out, "    ")?;

        for (i, (cell, size)) in row.iter().zip(&widths).enumerate() {
            let pad = size - cell.width();

            if i == 0 {
                write!(out, "{cell}{:pad$}", "")?;
            } else {
                write!(out, "  {:pad$}{cell}", "")?;
            }
        }

        writeln!(out)?;

        if index == 0 {
            writeln!(out, "    \x1b[2m{}\x1b[0m", "─".repeat(columns))?;
        }
    }

    Ok(())
}
