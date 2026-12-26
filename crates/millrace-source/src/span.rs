use std::ops::Range;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SourceRevision {
    pub file: u32,
    pub revision: u32,
}

/// Half-open range checked at construction against its source snapshot.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SourceSpan {
    source: SourceRevision,
    start: u32,
    end: u32,
}

impl SourceSpan {
    pub fn source(self) -> SourceRevision {
        self.source
    }

    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

pub struct SourceFile<'a> {
    pub revision: SourceRevision,
    pub text: &'a str,
}

impl<'a> SourceFile<'a> {
    pub fn span(&self, range: Range<usize>) -> Option<SourceSpan> {
        self.text.get(range.clone())?;

        Some(SourceSpan {
            source: self.revision,
            start: range.start.try_into().ok()?,
            end: range.end.try_into().ok()?,
        })
    }

    pub fn slice(&self, span: SourceSpan) -> Option<&'a str> {
        if self.revision != span.source {
            return None;
        }

        self.text.get(span.range())
    }
}
