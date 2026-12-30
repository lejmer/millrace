use crate::lexer::{Spelling, Token, scan};
use millrace_base::{Cancellation, Cancelled};
use millrace_diagnostics::ExpectedSyntax;
use millrace_diagnostics::{DiagnosticBag, Issue, IssueKind};
use millrace_source::SourceSnapshot;
use millrace_syntax::TokenKind;
use millrace_syntax::{GreenBuilder, Kind, SyntaxTree};

#[derive(Clone, Debug)]
pub struct Parsed {
    pub tree: SyntaxTree,
    pub diagnostics: DiagnosticBag,
    pub stats: ParseStats,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ParseStats {
    pub scanned: usize,
    pub reused: usize,
    pub tokens: usize,
}

pub fn parse(source: SourceSnapshot, c: &dyn Cancellation) -> Result<Parsed, Cancelled> {
    reparse(source, None, c)
}

/// Restore only complete top-level grammar boundaries. A clean prefix ends
/// in ';' or '}', neither of which can fuse with the text after it.
pub fn reparse(source: SourceSnapshot, previous: Option<&Parsed>, c: &dyn Cancellation) -> Result<Parsed, Cancelled> {
    c.check()?;

    let text = source.text();
    let mut p = Parser::new(&source, c);
    let mut blocks = Vec::new();
    let mut imports = true;
    let mut suffix = None;

    if let Some(old) =
        previous.filter(|d| d.diagnostics.is_empty() && d.tree.source().revision().file == source.revision().file)
    {
        let prev = old.tree.source().text();
        let mut prefix = 0;

        for (start, block) in old.tree.blocks() {
            c.check()?;

            let end = (*start + block.width()) as usize;

            if block.kind() == Kind::Trailing || text.get(prefix..end) != prev.get(prefix..end) {
                break;
            }

            if block.kind() == Kind::Declaration {
                imports = false
            }

            prefix = end;
            blocks.push(block.clone());
        }

        let mut end = prev.len();
        let mut head = text.len();
        let mut count = old.tree.blocks().len();

        for (start, _) in old.tree.blocks().iter().rev() {
            c.check()?;

            let start = *start as usize;

            if start < prefix || end - start > head - prefix {
                break;
            }

            let new_start = head - (end - start);

            if text.get(new_start..head) != prev.get(start..end) {
                break;
            }

            count -= 1;
            head = new_start;
            end = start;
        }

        if count < old.tree.blocks().len() {
            suffix = Some((head, &old.tree.blocks()[count..]));
        }

        p.cursor = prefix;
        p.stats.reused = blocks.len();
    }

    if blocks.is_empty() {
        p.start(Kind::Header);
        p.expect(TokenKind::Module);
        p.path();
        p.expect(TokenKind::Semicolon);
        p.end();
        blocks.push(p.builder.seal());
    }

    loop {
        c.check()?;

        if let Some((head, tail)) = suffix
            && p.cursor == head
            && p.errors.is_empty()
            && (imports || tail[0].1.kind() != Kind::Import)
        {
            p.stats.reused += tail.len();
            blocks.extend(tail.iter().map(|(_, b)| b.clone()));
            break;
        }

        if p.eof() {
            p.start(Kind::Trailing);
            p.trivia();
            p.end();

            if p.cancelled {
                return Err(Cancelled);
            }

            blocks.push(p.builder.seal());
            break;
        }

        let at = p.cursor;
        let import = p.at(TokenKind::Using) || (p.at(TokenKind::Export) && p.next_is(TokenKind::Using));

        if import {
            p.start(Kind::Import);

            if !imports {
                p.error(IssueKind::Unexpected, Some(TokenKind::Using))
            }

            p.eat(TokenKind::Export);
            p.expect(TokenKind::Using);
            p.path();

            if p.eat(TokenKind::Dot) {
                p.start(Kind::Selection);
                p.expect(TokenKind::LeftBrace);
                p.list(TokenKind::RightBrace, false, Parser::id);
                p.end();
            }

            p.expect(TokenKind::Semicolon);
        } else {
            imports = false;
            p.start(Kind::Declaration);
            p.eat(TokenKind::Export);
            p.declaration();
        }

        p.progress(at);
        p.end();
        blocks.push(p.builder.seal());
    }

    if p.cancelled {
        return Err(Cancelled);
    }

    c.check()?;

    let diagnostics = p.errors.into_iter().collect();
    let stats = p.stats;

    Ok(Parsed {
        tree: SyntaxTree::new(source, blocks),
        diagnostics,
        stats,
    })
}

pub(crate) struct Parser<'a> {
    source: &'a SourceSnapshot,
    stop: &'a dyn Cancellation,
    builder: GreenBuilder,
    errors: Vec<Issue>,
    pub cursor: usize,
    look: [Option<Token>; 3],
    cancelled: bool,
    depth: u16,
    stats: ParseStats,
}

impl<'a> Parser<'a> {
    fn new(source: &'a SourceSnapshot, stop: &'a dyn Cancellation) -> Self {
        Self {
            source,
            stop,
            builder: GreenBuilder::default(),
            errors: vec![],
            cursor: 0,
            look: [None; 3],
            cancelled: false,
            depth: 0,
            stats: ParseStats::default(),
        }
    }

    fn scan_at(&mut self, offset: usize) -> Token {
        match scan(self.source.text(), offset, self.stop) {
            Ok(t) => {
                self.stats.scanned += t.end - t.start;

                t
            }
            Err(_) => {
                self.cancelled = true;

                Token {
                    start: offset,
                    end: offset,
                    kind: TokenKind::Eof,
                    leading: None,
                }
            }
        }
    }

    fn get(&mut self, n: usize) -> Token {
        if let Some(t) = self.look[n] {
            return t;
        }

        let mut i = if n == 0 {
            self.cursor
        } else {
            self.get(n - 1).end
        };

        let start = i;
        let mut leading = None;

        loop {
            let mut t = self.scan_at(i);

            if !t.kind.trivia() {
                t.leading = leading;
                self.look[n] = Some(t);

                return t;
            }

            leading = (i == start).then_some(t.kind);
            i = t.end;
        }
    }

    /// Parse in place so a successful specialisation needs no second scan.
    /// Retain the cost of speculative scans and never undo cancellation.
    pub fn specialise(&mut self) -> bool {
        use TokenKind::*;

        let second = self.get(1).kind;

        if !(second.is_identifier()
            || second.is_integer()
            || matches!(second, LeftBracket | Func | Question | Unit | View))
        {
            return false;
        }

        // The usual comparison (x < limit) needs no speculative nodes.
        if (second.is_identifier() || second.is_integer())
            && !matches!(self.get(2).kind, Less | Greater | Comma | Dot | LeftBracket | Question)
        {
            return false;
        }

        let checkpoint = self.builder.checkpoint();

        let (cursor, look, tokens, errors) = (self.cursor, self.look, self.stats.tokens, self.errors.len());

        self.start(Kind::Specialise);
        self.type_args();
        self.end();

        if self.errors.len() == errors
            && matches!(
                self.token(),
                LeftParen
                    | LeftBrace
                    | LeftBracket
                    | Dot
                    | Transpose
                    | Question
                    | Comma
                    | Semicolon
                    | RightParen
                    | RightBracket
                    | RightBrace
                    | Plus
                    | Minus
                    | Then
                    | Else
                    | Equal
                    | NotEqual
                    | Eof
            )
        {
            return true;
        }

        self.builder.rewind(checkpoint);
        self.errors.truncate(errors);
        self.cursor = cursor;
        self.look = look;
        self.stats.tokens = tokens;

        false
    }

    fn trivia(&mut self) {
        let next = self.get(0);
        let end = next.start;

        // A single run (usually whitespace) needs no second scan.
        // Mixed trivia is replayed to bound the cursor's retained storage.
        if let Some(kind) = next.leading {
            self.builder.token(kind, (end - self.cursor) as u32);
            self.cursor = end;
            return;
        }

        while self.cursor < end {
            let t = self.scan_at(self.cursor);

            if self.cancelled {
                return;
            }

            self.cursor = t.end;
            self.builder.token(t.kind, (t.end - t.start) as u32);
        }
    }

    pub fn start(&mut self, k: Kind) {
        self.builder.start(k)
    }

    pub fn end(&mut self) {
        self.builder.finish()
    }

    pub fn token(&mut self) -> TokenKind {
        self.get(0).kind
    }

    pub fn follows_name(&mut self, kind: TokenKind) -> bool {
        self.get(2).kind == kind
    }

    pub fn next_is_duration_unit(&mut self) -> bool {
        self.get(1).kind.nanos_per_unit().is_some()
    }

    pub fn next_is(&mut self, kind: TokenKind) -> bool {
        self.get(1).kind == kind
    }

    pub fn at(&mut self, kind: TokenKind) -> bool {
        self.token() == kind
    }

    pub fn eof(&mut self) -> bool {
        self.at(TokenKind::Eof)
    }

    pub fn bump(&mut self) {
        let t = self.get(0);

        self.consume(t, t.kind)
    }

    fn consume(&mut self, t: Token, expected: TokenKind) {
        if t.kind == TokenKind::Eof {
            return;
        }

        self.trivia();

        if self.cancelled {
            self.look = [None; 3];
            return;
        }

        if t.kind == TokenKind::Invalid {
            self.error(IssueKind::InvalidToken, None)
        }

        let width = (t.end - t.start) as u32;

        if expected == TokenKind::Identifier {
            self.builder.identifier(t.kind, width);
        } else {
            self.builder.token(t.kind, width);
        }

        self.cursor = t.end;
        self.look = [self.look[1], self.look[2], None];
        self.stats.tokens += 1;
    }

    pub fn eat(&mut self, kind: TokenKind) -> bool {
        if self.at(kind) {
            self.bump();

            true
        } else {
            false
        }
    }

    pub fn error(&mut self, k: IssueKind, why: Option<TokenKind>) {
        let t = self.get(0);
        let span = self.source.span(t.start..t.end).unwrap();

        let issue = match why.map(crate::lexer::spelling) {
            Some(Spelling::Literal(token)) => Issue::token(span, k, token),
            Some(Spelling::Category(expected)) => Issue::new(span, IssueKind::ExpectedSyntax(expected)),
            None => Issue::new(span, k),
        };

        self.errors.push(issue);
    }

    pub fn missing(&mut self, what: ExpectedSyntax) {
        let t = self.get(0);
        let span = self.source.span(t.start..t.end).unwrap();

        self.errors.push(Issue::new(span, IssueKind::ExpectedSyntax(what)));

        self.builder.leaf(Kind::Missing, 0)
    }

    pub fn expect(&mut self, kind: TokenKind) {
        let t = self.get(0);

        let ok = match kind {
            TokenKind::Identifier => t.kind.is_identifier(),
            TokenKind::Integer => t.kind.is_integer(),
            _ => t.kind == kind,
        };

        if ok {
            self.consume(t, kind)
        } else {
            self.error(IssueKind::Expected, Some(kind));
            self.builder.leaf(Kind::Missing, 0);
        }
    }

    pub fn id(&mut self) {
        self.expect(TokenKind::Identifier)
    }

    pub fn skip(&mut self) {
        if !self.eof() {
            self.error(IssueKind::Unexpected, None);
            self.start(Kind::Skipped);
            self.bump();

            self.end()
        }
    }

    pub fn progress(&mut self, at: usize) {
        if self.cursor == at {
            self.skip()
        }
    }

    pub fn list(&mut self, close: TokenKind, empty: bool, item: impl Fn(&mut Self)) {
        if empty && self.eat(close) {
            return;
        }

        loop {
            let at = self.cursor;

            item(self);

            if at == self.cursor || !self.eat(TokenKind::Comma) || self.at(close) {
                break;
            }
        }

        self.expect(close)
    }

    pub fn nested(&mut self, f: fn(&mut Self)) {
        if self.depth >= 64 {
            self.error(IssueKind::DepthLimit, None);
            self.skip();
            return;
        }

        self.depth += 1;
        f(self);
        self.depth -= 1;
    }

    pub fn path(&mut self) {
        self.start(Kind::Path);
        self.id();

        while self.at(TokenKind::Dot) && !self.next_is(TokenKind::LeftBrace) {
            self.bump();

            self.id()
        }

        self.end()
    }
}
