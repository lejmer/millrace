//! Width decisions are independent of terminal escape sequences.
use super::style::Palette;
use std::{
    collections::BTreeMap,
    fmt::Display,
    io::{self, Write},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy)]
pub struct Layout {
    pub width: usize,
    pub full_names: bool,
    pub paint: Palette,
}

impl Layout {
    /// The next section supplies its own gap. Add one after the hint only
    /// when continuing directly with content in the same section.
    pub fn hint(self, out: &mut impl Write, indent: usize, text: impl Display) -> io::Result<()> {
        let text = text.to_string();
        let available = self.width.saturating_sub(indent);
        let mut rest = text.as_str();

        writeln!(out)?;

        loop {
            let mut used = 0;
            let mut split = None;

            for (at, ch) in rest.char_indices() {
                if ch.is_whitespace() && at != 0 {
                    split = Some(at);
                }

                used += ch.width().unwrap_or_default();

                if used > available && split.is_some() {
                    break;
                }
            }

            if used <= available || split.is_none() {
                return writeln!(out, "{:indent$}{}", "", self.paint.symbol(rest));
            }

            let at = split.unwrap();

            writeln!(out, "{:indent$}{}", "", self.paint.symbol(&rest[..at]))?;
            rest = rest[at..].trim_start();
        }
    }

    /// Keep a full identifier, moving the status to its own line when needed.
    pub fn title(self, out: &mut impl Write, kind: &str, name: &str, status: &str, finding: bool) -> io::Result<()> {
        let p = self.paint;
        let heading = kind.width() + 2 + name.width();

        let join = if heading <= self.width {
            "  "
        } else {
            "\n"
        };

        write!(out, "{}{join}{}", p.header(kind), p.name(name))?;

        if heading + 5 + status.width() <= self.width {
            write!(out, "  {}  ", p.symbol("·"))?;
        } else {
            writeln!(out)?;
        }

        if finding {
            writeln!(out, "{}", p.finding(status))
        } else {
            writeln!(out, "{}", p.value(status))
        }
    }

    /// Localised field names are explanatory text. Keep them intact at
    /// narrow widths, stacking values when they cannot fit alongside.
    pub fn fields(
        self,
        out: &mut impl Write,
        locale: millrace_messages::Locale,
        rows: &[(millrace_messages::Label, String)],
    ) -> io::Result<()> {
        let layout = Self { full_names: true, ..self };
        let names = layout.names(rows.iter().map(|(key, _)| locale.label(*key)), 4);

        for (i, (_, value)) in rows.iter().enumerate() {
            write!(out, "    ")?;
            names.field(out, layout, 4, i, value.width(), layout.paint.value(value))?;
        }

        Ok(())
    }

    /// Resolve labels together so shortening can never hide a distinction.
    pub fn names(self, labels: impl IntoIterator<Item = String>, indent: usize) -> Names {
        let mut labels: Vec<_> = labels.into_iter().collect();
        let limit = self.width.saturating_sub(indent) / 2;

        if !self.full_names && labels.iter().any(|label| label.width() > limit) {
            let mut shortened = BTreeMap::new();

            for (i, label) in labels.iter().enumerate() {
                if let Some(short) = shorten(label, limit) {
                    shortened.entry(short).and_modify(|entry| *entry = None).or_insert(Some(i));
                }
            }

            // Ambiguous labels stay complete and may force a stacked layout.
            for (short, index) in shortened {
                if let Some(i) = index {
                    labels[i] = short;
                }
            }
        }

        let width = labels.iter().map(|s| s.width()).max().unwrap_or_default();

        Names { labels, width }
    }

    /// Keep a two-column gap or put the complete value on the next line.
    pub fn gap(
        self,
        out: &mut impl Write,
        indent: usize,
        label_width: usize,
        column: usize,
        value_width: usize,
    ) -> io::Result<()> {
        if indent + column + 2 + value_width > self.width {
            write!(out, "\n{:pad$}", "", pad = indent + 2)
        } else {
            write!(out, "{:pad$}", "", pad = column + 2 - label_width)
        }
    }
}

#[derive(Default)]
pub struct Names {
    pub labels: Vec<String>,
    pub width: usize,
}

impl Names {
    pub fn field(
        &self,
        out: &mut impl Write,
        layout: Layout,
        indent: usize,
        index: usize,
        value_width: usize,
        content: impl Display,
    ) -> io::Result<()> {
        let label = &self.labels[index];

        write!(out, "{}", layout.paint.name(label))?;
        layout.gap(out, indent, label.width(), self.width, value_width)?;

        writeln!(out, "{content}")
    }
}

fn shorten(label: &str, limit: usize) -> Option<String> {
    if label.width() <= limit || limit < 5 {
        return None;
    }

    // Preserve the outer scope and as many complete trailing segments as fit.
    if let Some((first, rest)) = label.split_once('.') {
        let mut available = limit.saturating_sub(first.width() + 3);
        let mut start = rest.len();

        for part in rest.rsplit('.') {
            let cost = part.width() + usize::from(start != rest.len());

            if cost > available {
                break;
            }

            available -= cost;
            start -= part.len() + usize::from(start != rest.len());
        }

        if start < rest.len() {
            return Some(format!("{first}.….{}", &rest[start..]));
        }
    }

    let mut left = (limit - 1) / 2;
    let mut right = limit - 1 - left;
    let mut start = 0;
    let mut end = label.len();

    for c in label.chars() {
        let w = c.width().unwrap_or_default();

        if w > left {
            break;
        }

        left -= w;
        start += c.len_utf8();
    }

    for c in label.chars().rev() {
        let w = c.width().unwrap_or_default();

        if w > right {
            break;
        }

        right -= w;
        end -= c.len_utf8();
    }

    Some(format!("{}…{}", &label[..start], &label[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortening_is_unambiguous_and_measures_columns() {
        assert_eq!(shorten("fund.europe.portfolio.rate", 21).unwrap(), "fund.….portfolio.rate");
        assert_eq!(shorten("abcdefghijklmnop", 9).unwrap(), "abcd…mnop");
        assert!(shorten("基金管理公司持仓", 9).unwrap().width() <= 9);

        let layout = Layout {
            width: 26,
            full_names: false,
            paint: Palette(false),
        };

        let original = ["fund.europe.rate", "fund.asia.rate"].map(String::from);

        assert_eq!(layout.names(original.clone(), 4).labels, original);

        assert_eq!(
            Layout { full_names: true, ..layout }.names(original.clone(), 4).labels,
            original
        );
    }
}
