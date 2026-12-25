use crate::{SourceFile, SourceRevision, SourceSpan};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
    Utf32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceError {
    TooLarge,
    InvalidRange,
    StaleRevision,
    InvalidUtf8(usize),
}

#[derive(Debug)]
struct Lines {
    starts: Vec<u32>,
    wide: Vec<Width>,
}
#[derive(Debug)]
struct Width {
    end: u32,
    extra16: u32,
    extra32: u32,
}
impl Lines {
    fn new(s: &str) -> Self {
        let mut starts = vec![0];
        let mut wide = Vec::new();
        let (mut extra16, mut extra32) = (0, 0);
        for (i, c) in s.char_indices() {
            if c == '\n' {
                starts.push(i as u32 + 1);
            }
            if !c.is_ascii() {
                extra16 += (c.len_utf8() - c.len_utf16()) as u32;
                extra32 += c.len_utf8() as u32 - 1;
                wide.push(Width {
                    end: (i + c.len_utf8()) as u32,
                    extra16,
                    extra32,
                });
            }
        }
        Self { starts, wide }
    }
    fn units(&self, byte: u32, e: Encoding) -> u32 {
        if e == Encoding::Utf8 {
            return byte;
        }
        let n = self.wide.partition_point(|w| w.end <= byte);
        if n == 0 {
            return byte;
        }
        let w = &self.wide[n - 1];
        byte - if e == Encoding::Utf16 {
            w.extra16
        } else {
            w.extra32
        }
    }
}

/// Immutable source revision. Clones share both bytes and derived tables.
#[derive(Debug, Clone)]
pub struct SourceSnapshot(Arc<Data>);
#[derive(Debug)]
struct Data {
    revision: SourceRevision,
    origin: Arc<str>,
    text: Arc<str>,
    lines: OnceLock<Lines>,
}
impl SourceSnapshot {
    pub fn from_bytes(
        rev: SourceRevision,
        origin: impl Into<Arc<str>>,
        bytes: &[u8],
    ) -> Result<Self, SourceError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| SourceError::InvalidUtf8(e.valid_up_to()))?;
        Self::new(rev, origin, text)
    }
    pub fn new(
        revision: SourceRevision,
        origin: impl Into<Arc<str>>,
        text: impl Into<Arc<str>>,
    ) -> Result<Self, SourceError> {
        let text = text.into();
        u32::try_from(text.len()).map_err(|_| SourceError::TooLarge)?;
        Ok(Self(Arc::new(Data {
            revision,
            origin: origin.into(),
            text,
            lines: OnceLock::new(),
        })))
    }
    pub fn revision(&self) -> SourceRevision {
        self.0.revision
    }
    pub fn text(&self) -> &str {
        &self.0.text
    }
    pub fn origin(&self) -> &str {
        &self.0.origin
    }
    pub fn file(&self) -> SourceFile<'_> {
        SourceFile {
            revision: self.revision(),
            text: self.text(),
        }
    }
    pub fn span(&self, r: Range<usize>) -> Option<SourceSpan> {
        self.file().span(r)
    }
    pub fn slice(&self, s: SourceSpan) -> Option<&str> {
        self.file().slice(s)
    }
    fn lines(&self) -> &Lines {
        self.0.lines.get_or_init(|| Lines::new(self.text()))
    }
    /// Start offsets, including a final empty line after a trailing newline.
    pub fn line_starts(&self) -> &[u32] {
        &self.lines().starts
    }
    fn line_range(&self, line: usize) -> Option<Range<usize>> {
        let starts = &self.lines().starts;
        let start = *starts.get(line)? as usize;
        let end = if let Some(&next) = starts.get(line + 1) {
            let lf = next as usize - 1;
            if lf > start && self.text().as_bytes()[lf - 1] == b'\r' {
                lf - 1
            } else {
                lf
            }
        } else {
            self.text().len()
        };
        Some(start..end)
    }
    pub fn position(&self, offset: usize, e: Encoding) -> Option<Position> {
        if !self.text().is_char_boundary(offset) {
            return None;
        }
        let lines = self.lines();
        let line = lines.starts.partition_point(|&b| b as usize <= offset) - 1;
        let range = self.line_range(line)?;
        if offset > range.end {
            return None;
        }
        Some(Position {
            line: line as u32,
            character: lines.units(offset as u32, e) - lines.units(range.start as u32, e),
        })
    }
    pub fn offset(&self, p: Position, e: Encoding) -> Option<usize> {
        let range = self.line_range(p.line as usize)?;
        let lines = self.lines();
        let target = lines
            .units(range.start as u32, e)
            .checked_add(p.character)?;
        if target > lines.units(range.end as u32, e) {
            return None;
        }
        // Invert the cumulative width table, then reject interior scalar offsets.
        let extra = |w: &Width| match e {
            Encoding::Utf8 => 0,
            Encoding::Utf16 => w.extra16,
            Encoding::Utf32 => w.extra32,
        };
        let i = lines.wide.partition_point(|w| w.end - extra(w) <= target);
        let byte = target.checked_add(if i == 0 { 0 } else { extra(&lines.wide[i - 1]) })? as usize;
        self.text().is_char_boundary(byte).then_some(byte)
    }
    pub fn edit(
        &self,
        revision: u32,
        span: SourceSpan,
        replacement: &str,
    ) -> Result<Self, SourceError> {
        if revision <= self.revision().revision || span.source() != self.revision() {
            return Err(SourceError::StaleRevision);
        }
        let r = span.range();
        self.slice(span).ok_or(SourceError::InvalidRange)?;
        let n = (self.text().len() - r.len())
            .checked_add(replacement.len())
            .ok_or(SourceError::TooLarge)?;
        u32::try_from(n).map_err(|_| SourceError::TooLarge)?;
        let mut s = String::with_capacity(n);
        s.push_str(&self.text()[..r.start]);
        s.push_str(replacement);
        s.push_str(&self.text()[r.end..]);
        Self::new(
            SourceRevision {
                file: self.revision().file,
                revision,
            },
            self.0.origin.clone(),
            s,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Encoding, Position, SourceSnapshot};
    use crate::SourceRevision;
    #[test]
    fn boundaries_and_revisions() {
        let s = SourceSnapshot::new(
            SourceRevision {
                file: 1,
                revision: 0,
            },
            "a",
            "é🦀\r\nä\n",
        )
        .unwrap();
        assert!(s.0.lines.get().is_none());
        for e in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            for i in [0, 2, 6, 8, 10, 11] {
                assert_eq!(s.offset(s.position(i, e).unwrap(), e), Some(i));
            }
            for i in [1, 3, 4, 5, 7, 9, 12] {
                assert_eq!(s.position(i, e), None);
            }
        }
        assert_eq!(
            s.offset(
                Position {
                    line: 0,
                    character: 2
                },
                Encoding::Utf16
            ),
            None
        );
        let old = s.span(2..6).unwrap();
        let next = s.edit(1, old, "x").unwrap();
        assert!(next.slice(old).is_none());
        assert_eq!(s.slice(old), Some("🦀"));
        assert_eq!(next.text(), "éx\r\nä\n");
        assert!(next.edit(2, old, "").is_err());
    }
}
