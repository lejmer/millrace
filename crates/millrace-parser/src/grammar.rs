use crate::parser::Parser;
use millrace_syntax::Kind as K;
impl Parser<'_> {
    pub fn ty(&mut self) {
        self.nested(Self::type_body)
    }
    fn type_body(&mut self) {
        self.start(K::Type);
        if self.eat("[") {
            self.ty();
            self.expect("]")
        } else if self.eat("func") {
            self.params(false);
            self.expect("->");
            self.ty()
        } else {
            self.path();
            if self.at("<") {
                self.type_args()
            }
            if self.eat("[") {
                self.units();
                self.expect("]")
            }
        }
        self.end()
    }
    pub fn annotation(&mut self) {
        if self.eat(":") {
            self.ty()
        }
    }
    pub fn type_args(&mut self) {
        self.start(K::TypeArguments);
        self.expect("<");
        self.list(">", false, |p| {
            if p.at("?") || p.kind() == K::Integer {
                p.bump()
            } else {
                p.ty()
            }
        });
        self.end()
    }
    fn units(&mut self) {
        self.start(K::UnitProduct);
        loop {
            self.start(K::UnitFactor);
            if self.eat("(") {
                self.nested(Self::units);
                self.expect(")")
            } else if !self.eat("1") {
                self.path();
                if self.at("<") {
                    self.type_args()
                }
            }
            if self.eat("^") {
                self.eat("-");
                self.want(K::Integer, "integer")
            }
            self.end();
            if !self.eat("*") && !self.eat("/") {
                break;
            }
        }
        self.end()
    }
    pub fn generics(&mut self) {
        if !self.at("<") {
            return;
        }
        self.start(K::GenericList);
        self.bump();
        self.list(">", false, |p| {
            p.start(K::Generic);
            if p.eat("const") {
                p.id();
                p.expect(":");
                p.path()
            } else {
                p.id();
                if p.eat(":") {
                    p.path()
                }
                if p.eat("=") {
                    p.ty()
                }
            }
            p.end()
        });
        self.end()
    }
    pub fn params(&mut self, defaults: bool) {
        self.start(K::Parameters);
        self.expect("(");
        if !self.at(")") {
            loop {
                let at = self.cursor;
                self.start(K::Parameter);
                self.eat("pos");
                self.id();
                self.expect(":");
                self.ty();
                if defaults && self.eat("=") {
                    self.expr()
                }
                self.end();
                if self.cursor == at || !self.eat(",") || self.at(")") {
                    break;
                }
            }
        }
        self.expect(")");
        self.end()
    }
    fn clause(&mut self, invariant: bool) {
        self.start(K::Contract);
        if invariant || !self.eat("ensures") {
            self.eat("static");
            self.expect("requires")
        }
        self.expect("(");
        self.list(")", false, Self::expr);
        self.end()
    }
    pub fn contracts(&mut self, invariant: bool) {
        loop {
            match self.text() {
                "requires" | "static" => self.clause(invariant),
                "ensures" if !invariant => self.clause(false),
                "when" if !invariant => {
                    self.start(K::Guard);
                    self.bump();
                    self.expect("(");
                    self.expr();
                    self.expect(")");
                    self.expect("{");
                    if !matches!(self.text(), "static" | "requires" | "ensures") {
                        self.missing("obligation")
                    }
                    while matches!(self.text(), "static" | "requires" | "ensures") {
                        self.clause(false)
                    }
                    self.expect("}");
                    self.end()
                }
                _ => break,
            }
        }
    }
    pub fn fields(&mut self) {
        self.expect("{");
        if self.at("}") {
            self.missing("field")
        }
        while !self.at("}") && !self.eof() {
            let at = self.cursor;
            self.start(K::Field);
            self.id();
            self.expect(":");
            self.ty();
            self.expect(";");
            self.end();
            self.progress(at)
        }
        self.expect("}")
    }
    pub fn premise(&mut self) {
        self.start(K::Premise);
        while self.at("@") {
            self.start(K::Metadata);
            self.bump();
            self.id();
            self.expect("(");
            if matches!(self.kind(), K::String | K::Integer) {
                self.bump()
            } else {
                self.missing("metadata literal")
            }
            self.expect(")");
            self.end()
        }
        if matches!(
            self.text(),
            "initial" | "institutional" | "behavioural" | "scenario" | "observation"
        ) {
            self.bump()
        }
        self.expect("premise");
        self.id();
        self.expect("=");
        self.expr();
        self.expect(";");
        self.end()
    }
}
