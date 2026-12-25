use crate::lexer::{Token, scan};
use millrace_base::{Cancellation, Cancelled};
use millrace_diagnostics::{DiagnosticBag, Issue, IssueKind};
use millrace_source::SourceSnapshot;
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
pub fn reparse(
    source: SourceSnapshot,
    previous: Option<&Parsed>,
    c: &dyn Cancellation,
) -> Result<Parsed, Cancelled> {
    c.check()?;
    let text = source.text();
    let mut p = Parser::new(&source, c);
    let mut blocks = Vec::new();
    let mut imports = true;
    let mut suffix = None;
    if let Some(old) = previous.filter(|d| {
        d.diagnostics.is_empty() && d.tree.source().revision().file == source.revision().file
    }) {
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
        p.expect("module");
        p.path();
        p.expect(";");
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
        let import = p.at("using") || (p.at("export") && p.next_is("using"));
        if import {
            p.start(Kind::Import);
            if !imports {
                p.error(IssueKind::Unexpected, "using")
            }
            p.eat("export");
            p.expect("using");
            p.path();
            if p.eat(".") {
                p.start(Kind::Selection);
                p.expect("{");
                p.list("}", false, Parser::id);
                p.end();
            }
            p.expect(";");
        } else {
            imports = false;
            p.start(Kind::Declaration);
            p.eat("export");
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
    look: [Option<Token>; 2],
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
            look: [None, None],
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
                    kind: Kind::Trailing,
                }
            }
        }
    }
    fn get(&mut self, n: usize) -> Token {
        if let Some(t) = self.look[n] {
            return t;
        }
        let mut i = if n == 0 { self.cursor } else { self.get(0).end };
        loop {
            let t = self.scan_at(i);
            if !t.kind.trivia() {
                self.look[n] = Some(t);
                return t;
            }
            i = t.end;
        }
    }
    fn trivia(&mut self) {
        let end = self.get(0).start;
        while self.cursor < end {
            let t = self.scan_at(self.cursor);
            if self.cancelled {
                return;
            }
            self.cursor = t.end;
            self.builder.leaf(t.kind, (t.end - t.start) as u32);
        }
    }
    pub fn start(&mut self, k: Kind) {
        self.builder.start(k)
    }
    pub fn end(&mut self) {
        self.builder.finish()
    }
    pub fn kind(&mut self) -> Kind {
        self.get(0).kind
    }
    pub fn text(&mut self) -> &'a str {
        self.get(0).text(self.source.text())
    }
    pub fn next_is(&mut self, s: &str) -> bool {
        self.get(1).text(self.source.text()) == s
    }
    pub fn at(&mut self, s: &str) -> bool {
        self.text() == s
    }
    pub fn eof(&mut self) -> bool {
        self.kind() == Kind::Trailing
    }
    pub fn bump(&mut self) {
        let t = self.get(0);
        if t.kind == Kind::Trailing {
            return;
        }
        self.trivia();
        if self.cancelled {
            self.look = [None, None];
            return;
        }
        if t.kind == Kind::Invalid {
            self.error(IssueKind::InvalidToken, "")
        }
        self.builder.leaf(t.kind, (t.end - t.start) as u32);
        self.cursor = t.end;
        self.look = [self.look[1], None];
        self.stats.tokens += 1;
    }
    pub fn eat(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.bump();
            true
        } else {
            false
        }
    }
    pub fn error(&mut self, k: IssueKind, why: &'static str) {
        let t = self.get(0);
        let span = self.source.span(t.start..t.end).unwrap();
        self.errors.push(Issue::new(span, k, why));
    }
    pub fn missing(&mut self, what: &'static str) {
        self.error(IssueKind::Expected, what);
        self.builder.leaf(Kind::Missing, 0)
    }
    pub fn expect(&mut self, s: &'static str) {
        if !self.eat(s) {
            self.missing(s)
        }
    }
    pub fn want(&mut self, k: Kind, name: &'static str) {
        if self.kind() == k {
            self.bump()
        } else {
            self.missing(name)
        }
    }
    pub fn id(&mut self) {
        self.want(Kind::Identifier, "identifier")
    }
    pub fn skip(&mut self) {
        if !self.eof() {
            self.error(IssueKind::Unexpected, "");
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
    pub fn list(&mut self, close: &'static str, empty: bool, item: fn(&mut Self)) {
        if empty && self.eat(close) {
            return;
        }
        loop {
            let at = self.cursor;
            item(self);
            if at == self.cursor || !self.eat(",") || self.at(close) {
                break;
            }
        }
        self.expect(close)
    }
    pub fn nested(&mut self, f: fn(&mut Self)) {
        if self.depth >= 64 {
            self.error(IssueKind::DepthLimit, "64");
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
        while self.at(".") && !self.next_is("{") {
            self.bump();
            self.id()
        }
        self.end()
    }
}
