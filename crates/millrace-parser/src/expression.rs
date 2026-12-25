use crate::parser::Parser;
use millrace_syntax::Kind as K;
impl Parser<'_> {
    pub fn expr(&mut self) {
        self.nested(Self::expression)
    }
    fn expression(&mut self) {
        if self.at("if") {
            self.start(K::Conditional);
            self.bump();
            self.expr();
            self.expect("then");
            self.expr();
            self.expect("else");
            self.expr();
            self.end()
        } else {
            self.infix(0)
        }
    }
    fn infix(&mut self, level: usize) {
        const LEVELS: [(K, &[&str]); 5] = [
            (K::Or, &["||"]),
            (K::And, &["&&"]),
            (K::Compare, &["==", "!=", "<", ">", "<=", ">="]),
            (K::Sum, &["+", "-"]),
            (K::Product, &["*", "/", "@", "\\"]),
        ];
        let Some(&(kind, ops)) = LEVELS.get(level) else {
            self.prefix();
            return;
        };
        self.start(kind);
        self.infix(level + 1);
        while ops.contains(&self.text()) {
            self.bump();
            self.infix(level + 1);
            if kind == K::Compare {
                break;
            }
        }
        self.end();
    }
    fn prefix(&mut self) {
        if matches!(self.text(), "-" | "!") {
            self.start(K::Unary);
            self.bump();
            self.nested(Self::prefix);
            self.end()
        } else {
            self.start(K::Power);
            self.postfix();
            if self.eat("^") {
                self.nested(Self::prefix)
            }
            self.end()
        }
    }
    fn postfix(&mut self) {
        self.start(K::Postfix);
        match self.text() {
            "(" => {
                self.start(K::Group);
                self.bump();
                self.expr();
                self.expect(")");
                self.end()
            }
            "[" => {
                self.start(K::Sequence);
                self.bump();
                self.list("]", true, Self::expr);
                self.end()
            }
            "result" | "true" | "false" | "baseline" | "treatment" => self.bump(),
            _ if matches!(self.kind(), K::Identifier | K::Integer | K::Decimal) => self.bump(),
            _ => self.missing("expression"),
        }
        loop {
            match self.text() {
                "." => {
                    self.start(K::Member);
                    self.bump();
                    self.id();
                    self.end()
                }
                "[" => {
                    self.start(K::Index);
                    self.bump();
                    self.expr();
                    if self.eat(",") {
                        self.expr()
                    }
                    self.expect("]");
                    self.end()
                }
                "'" => {
                    self.start(K::Transpose);
                    self.bump();
                    self.end()
                }
                "::" => {
                    self.start(K::Specialise);
                    self.bump();
                    self.type_args();
                    self.end()
                }
                "(" => self.arguments(),
                _ => break,
            }
        }
        self.end()
    }
    pub fn arguments(&mut self) {
        self.start(K::Arguments);
        self.expect("(");
        self.list(")", true, |p| {
            p.start(K::Argument);
            if p.kind() == K::Identifier && p.next_is("=") {
                p.bump();
                p.bump()
            }
            p.expr();
            p.end()
        });
        self.end()
    }
    pub fn range(&mut self) {
        self.start(K::Range);
        if !self.eat("..") {
            self.expect("..=")
        }
        self.expr();
        self.end()
    }
    pub fn block(&mut self) {
        self.nested(Self::body)
    }
    fn body(&mut self) {
        self.start(K::Block);
        self.expect("{");
        while !self.eof() && !self.at("}") {
            let at = self.cursor;
            match self.text() {
                "return" => {
                    self.start(K::Return);
                    self.bump();
                    self.expr();
                    self.expect(";");
                    self.end()
                }
                "let" => {
                    self.start(K::Let);
                    self.bump();
                    self.eat("mut");
                    self.id();
                    self.annotation();
                    self.expect("=");
                    self.expr();
                    self.expect(";");
                    self.end()
                }
                "if" => self.branch(),
                "for" => {
                    self.start(K::Loop);
                    self.bump();
                    self.id();
                    self.expect("in");
                    self.expr();
                    if matches!(self.text(), ".." | "..=") {
                        self.range()
                    }
                    self.block();
                    self.end()
                }
                _ if self.kind() == K::Identifier => {
                    self.start(K::Assign);
                    self.id();
                    if matches!(
                        self.text(),
                        "=" | "+=" | "-=" | "*=" | "/=" | "@=" | "^=" | "\\="
                    ) {
                        self.bump()
                    } else {
                        self.missing("assignment")
                    }
                    self.expr();
                    self.expect(";");
                    self.end()
                }
                _ => self.skip(),
            }
            self.progress(at)
        }
        self.expect("}");
        self.end()
    }
    fn branch(&mut self) {
        self.start(K::If);
        self.bump();
        self.expr();
        self.block();
        if self.eat("else") {
            if self.at("if") {
                self.nested(Self::branch)
            } else {
                self.block()
            }
        }
        self.end()
    }
}
