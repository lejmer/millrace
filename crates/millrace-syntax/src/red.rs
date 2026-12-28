use crate::green::Entry;
use crate::{GreenBlock, Kind};
use millrace_source::{SourceSnapshot, SourceSpan};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct SyntaxTree {
    source: SourceSnapshot,
    blocks: Arc<[(u32, GreenBlock)]>,
}

impl SyntaxTree {
    pub fn new(source: SourceSnapshot, blocks: Vec<GreenBlock>) -> Self {
        let mut offset = 0u32;

        let blocks = blocks
            .into_iter()
            .map(|b| {
                let start = offset;

                offset = offset.checked_add(b.width()).expect("source capacity");

                (start, b)
            })
            .collect();

        assert_eq!(offset as usize, source.text().len());

        Self { source, blocks }
    }

    pub fn source(&self) -> &SourceSnapshot {
        &self.source
    }

    pub fn blocks(&self) -> &[(u32, GreenBlock)] {
        &self.blocks
    }

    pub fn roots(&self) -> impl ExactSizeIterator<Item = SyntaxNode<'_>> {
        self.blocks.iter().map(|(start, b)| SyntaxNode {
            source: &self.source,
            offset: *start,
            block: b,
            i: 0,
        })
    }

    pub fn tokens(&self) -> impl Iterator<Item = SyntaxNode<'_>> {
        self.roots().flat_map(|n| n.tokens())
    }

    /// A diagnostic can highlight only the operator of a left fold.
    /// Recover the exact prefix ending at this operator's right operand
    /// on demand, without storing a second origin table on every model.
    pub fn expression_span(&self, origin: SourceSpan) -> Option<SourceSpan> {
        if self.source.revision() != origin.source() {
            return None;
        }

        let Some(token) = self.token_at(origin.range().start) else {
            return Some(origin);
        };

        if token.span() != origin {
            return Some(origin);
        }

        let Some(parent) = token.parent() else {
            return Some(origin);
        };

        if !matches!(
            parent.kind(),
            Kind::Sum | Kind::Product | Kind::Compare | Kind::And | Kind::Or | Kind::Power
        ) {
            return Some(origin);
        }

        let mut rest = Children {
            node: parent,
            next: token.entry().after,
            end: parent.entry().after,
        };

        let rhs = rest.find(|n| !n.kind().trivia())?;

        self.source.span(parent.range().start..rhs.range().end)
    }

    pub fn token_at(&self, offset: usize) -> Option<SyntaxNode<'_>> {
        let i = self
            .blocks
            .partition_point(|(start, _)| *start as usize <= offset)
            .checked_sub(1)?;

        let (base, b) = &self.blocks[i];

        let index =
            b.0.partition_point(|e| e.start as usize <= offset - *base as usize)
                .checked_sub(1)?;

        let node = SyntaxNode {
            source: &self.source,
            offset: *base,
            block: b,
            i: index as u32,
        };

        (node.kind().token() && node.range().contains(&offset)).then_some(node)
    }
}

/// A red view is an occurrence in one snapshot, never an owning parent chain.
#[derive(Clone, Copy, Debug)]
pub struct SyntaxNode<'a> {
    source: &'a SourceSnapshot,
    offset: u32,
    block: &'a GreenBlock,
    i: u32,
}

impl<'a> SyntaxNode<'a> {
    fn entry(self) -> Entry {
        self.block.0[self.i as usize]
    }

    pub fn token_kind(self) -> Option<crate::TokenKind> {
        self.entry().token
    }

    pub fn kind(self) -> Kind {
        self.entry().kind
    }

    pub fn range(self) -> Range<usize> {
        let e = self.entry();

        (self.offset + e.start) as usize..(self.offset + e.end) as usize
    }

    pub fn span(self) -> SourceSpan {
        self.source.span(self.range()).expect("green span")
    }

    pub fn text(self) -> &'a str {
        &self.source.text()[self.range()]
    }

    pub fn parent(self) -> Option<Self> {
        let i = self.entry().parent;

        (i != u32::MAX).then_some(Self { i, ..self })
    }

    pub fn children(self) -> Children<'a> {
        Children {
            node: self,
            next: self.i + 1,
            end: self.entry().after,
        }
    }

    pub fn parts(self) -> impl Iterator<Item = Self> {
        self.children().filter(|n| !n.kind().trivia())
    }

    pub fn child(self, kind: Kind) -> Option<Self> {
        self.children().find(|n| n.kind() == kind)
    }

    pub fn name(self) -> Option<Self> {
        if self.kind() == Kind::EventOutput {
            return self.parts().nth(2).filter(|n| n.kind() == Kind::Identifier);
        }

        if self.kind() == Kind::Premise {
            return self
                .parts()
                .skip_while(|t| t.token_kind() != Some(crate::TokenKind::Premise))
                .find(|n| n.kind() == Kind::Identifier);
        }

        if matches!(
            self.kind(),
            Kind::ResearchSample
                | Kind::State
                | Kind::Next
                | Kind::Dataset
                | Kind::Data
                | Kind::Mapping
                | Kind::DataRole
                | Kind::Link
                | Kind::Send
                | Kind::Actor
                | Kind::Resource
                | Kind::Role
                | Kind::Owner
                | Kind::Population
                | Kind::Sample
                | Kind::Process
                | Kind::Occurrence
        ) {
            return self.parts().nth(1).filter(|n| n.kind() == Kind::Identifier);
        }

        self.child(Kind::Identifier)
    }

    pub fn descendants(self) -> impl DoubleEndedIterator<Item = Self> + Clone {
        (self.i..self.entry().after).map(move |i| Self { i, ..self })
    }

    pub fn tokens(self) -> impl DoubleEndedIterator<Item = Self> + Clone {
        self.descendants().filter(|n| n.kind().token())
    }

    pub fn significant(self) -> impl DoubleEndedIterator<Item = Self> + Clone {
        self.tokens().filter(|n| !n.kind().trivia())
    }

    /// Highlight only authored tokens. Leading trivia belongs to the lossless tree.
    pub fn significant_span(self) -> SourceSpan {
        let mut tokens = self.significant();

        let Some(first) = tokens.next() else {
            return self.span();
        };

        let last = tokens.next_back().unwrap_or(first);

        self.source
            .span(first.range().start..last.range().end)
            .expect("token boundaries")
    }

    pub fn trimmed(self) -> &'a str {
        if self.significant().next().is_none() {
            return "";
        }

        &self.source.text()[self.significant_span().range()]
    }
}

#[derive(Clone)]
pub struct Children<'a> {
    node: SyntaxNode<'a>,
    next: u32,
    end: u32,
}

impl<'a> Iterator for Children<'a> {
    type Item = SyntaxNode<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next >= self.end {
            return None;
        }

        let n = SyntaxNode { i: self.next, ..self.node };

        self.next = n.entry().after;

        Some(n)
    }
}
