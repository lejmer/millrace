use crate::green::Entry;
use crate::{GreenBlock, Kind};
use millrace_source::{SourceSnapshot, SourceSpan};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct SyntaxTree {
    source: SourceSnapshot,
    blocks: Arc<[(usize, GreenBlock)]>,
}

impl SyntaxTree {
    pub fn new(source: SourceSnapshot, blocks: Vec<GreenBlock>) -> Self {
        let mut offset = 0usize;

        let blocks = blocks
            .into_iter()
            .map(|b| {
                let start = offset;

                offset = offset.checked_add(b.width()).expect("source capacity");

                (start, b)
            })
            .collect();

        assert_eq!(offset, source.text().len());

        Self { source, blocks }
    }

    pub fn source(&self) -> &SourceSnapshot {
        &self.source
    }

    pub fn blocks(&self) -> &[(usize, GreenBlock)] {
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
        let i = self.blocks.partition_point(|(start, _)| *start <= offset).checked_sub(1)?;

        let (base, b) = &self.blocks[i];

        let index = b.partition(offset - *base).checked_sub(1)?;

        let node = SyntaxNode {
            source: &self.source,
            offset: *base,
            block: b,
            i: index,
        };

        (node.kind().token() && node.range().contains(&offset)).then_some(node)
    }
}

/// A red view is an occurrence in one snapshot, never an owning parent chain.
#[derive(Clone, Copy, Debug)]
pub struct SyntaxNode<'a> {
    source: &'a SourceSnapshot,
    offset: usize,
    block: &'a GreenBlock,
    i: usize,
}

impl<'a> SyntaxNode<'a> {
    fn entry(self) -> Entry {
        self.block.entry(self.i)
    }

    pub fn token_kind(self) -> Option<crate::TokenKind> {
        self.entry().token
    }

    pub fn kind(self) -> Kind {
        self.entry().kind
    }

    pub fn range(self) -> Range<usize> {
        let e = self.entry();

        (self.offset + e.start)..(self.offset + e.end)
    }

    pub fn span(self) -> SourceSpan {
        self.source.span(self.range()).expect("green span")
    }

    pub fn text(self) -> &'a str {
        &self.source.text()[self.range()]
    }

    pub fn parent(self) -> Option<Self> {
        let i = self.entry().parent;

        (i != usize::MAX).then_some(Self { i, ..self })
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

    /// Read only the declaration's leading trivia, including the export
    /// modifier's trivia. Never retain a copy in the green tree or the IR.
    pub fn documentation(self) -> Option<String> {
        let owner = match self.parent() {
            Some(parent) if matches!(parent.kind(), Kind::Declaration | Kind::Header) => parent,
            _ => self,
        };

        let start = owner.range().start;
        let end = owner.significant().next()?.range().start;
        let leading = &self.source.text()[start..end];

        // A noninitial node starts immediately after a previous token.
        // Its first line can only contain trailing comments on that token.
        let leading = if start == 0 {
            leading
        } else {
            leading.split_once('\n')?.1
        };

        let (lines, _) = leading.rsplit_once('\n')?;

        let mut length = 0;

        for line in lines.rsplit('\n') {
            if !line.trim_start_matches([' ', '\t']).starts_with("///") {
                break;
            }

            length += line.len() + usize::from(length != 0);
        }

        let block = &lines[lines.len() - length..];
        let mut text = String::with_capacity(block.len());

        for line in block.lines() {
            let body = line.trim_start_matches([' ', '\t']).strip_prefix("///")?;

            text.push_str(body.strip_prefix(' ').unwrap_or(body).trim_end_matches('\r'));
            text.push('\n');
        }

        text.pop();

        (!text.trim().is_empty()).then_some(text)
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
    next: usize,
    end: usize,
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
