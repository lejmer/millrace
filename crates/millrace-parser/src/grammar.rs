use crate::parser::Parser;
use millrace_diagnostics::ExpectedSyntax;
use millrace_syntax::Kind as K;
use millrace_syntax::TokenKind;

impl Parser<'_> {
    pub fn ty(&mut self) {
        self.nested(Self::type_body)
    }

    fn type_body(&mut self) {
        self.start(K::Type);

        if self.eat(TokenKind::View) {
            self.path();

            if self.at(TokenKind::Less) {
                self.type_args()
            }
        } else if self.eat(TokenKind::LeftBracket) {
            self.ty();

            self.expect(TokenKind::RightBracket)
        } else if self.eat(TokenKind::LeftParen) {
            self.ty();
            self.expect(TokenKind::Comma);
            self.list(TokenKind::RightParen, false, Self::ty);
        } else if self.eat(TokenKind::Func) || self.eat(TokenKind::Model) {
            self.params(false);
            self.expect(TokenKind::Arrow);

            self.ty()
        } else {
            self.path();

            if self.at(TokenKind::Less) {
                self.type_args()
            }

            if self.eat(TokenKind::LeftBracket) {
                self.units();

                self.expect(TokenKind::RightBracket)
            }
        }

        self.eat(TokenKind::Question);

        self.end()
    }

    pub fn annotation(&mut self) {
        if self.eat(TokenKind::Colon) {
            self.ty()
        }
    }

    pub fn type_args(&mut self) {
        self.start(K::TypeArguments);
        self.expect(TokenKind::Less);

        self.list(TokenKind::Greater, false, |p| {
            if p.eat(TokenKind::Unit) {
                p.expect(TokenKind::LeftBracket);
                p.units();
                p.expect(TokenKind::RightBracket);
            } else if p.at(TokenKind::Question) || p.token().is_integer() {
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

            if self.eat(TokenKind::LeftParen) {
                self.nested(Self::units);

                self.expect(TokenKind::RightParen)
            } else if !self.eat(TokenKind::One) {
                self.path();

                if self.at(TokenKind::Less) {
                    self.type_args()
                }
            }

            if self.eat(TokenKind::Power) {
                let fraction = self.eat(TokenKind::LeftParen);

                self.eat(TokenKind::Minus);
                self.expect(TokenKind::Integer);

                if fraction {
                    self.expect(TokenKind::Slash);
                    self.expect(TokenKind::Integer);

                    self.expect(TokenKind::RightParen)
                }
            }

            self.end();

            if !self.eat(TokenKind::Star) && !self.eat(TokenKind::Slash) {
                break;
            }
        }

        self.end()
    }

    pub fn generics(&mut self) {
        if !self.at(TokenKind::Less) {
            return;
        }

        self.start(K::GenericList);
        self.bump();

        self.list(TokenKind::Greater, false, |p| {
            p.start(K::Generic);

            if p.eat(TokenKind::Const) {
                p.id();
                p.expect(TokenKind::Colon);

                p.path()
            } else {
                p.id();

                if p.eat(TokenKind::Colon) {
                    if matches!(
                        p.token(),
                        TokenKind::SpaceKeyword | TokenKind::Qty | TokenKind::Unit | TokenKind::Point
                    ) {
                        p.start(K::Path);
                        p.bump();

                        p.end()
                    } else {
                        p.path();
                    }

                    if p.at(TokenKind::Less) {
                        p.type_args();
                    }
                }

                if p.eat(TokenKind::Assign) {
                    p.ty()
                }
            }

            p.end()
        });

        self.end()
    }

    pub fn params(&mut self, defaults: bool) {
        self.start(K::Parameters);
        self.expect(TokenKind::LeftParen);

        if !self.at(TokenKind::RightParen) {
            loop {
                let at = self.cursor;

                self.start(K::Parameter);
                self.eat(TokenKind::Pos);
                self.id();
                self.expect(TokenKind::Colon);
                self.ty();

                if defaults && self.eat(TokenKind::Assign) {
                    self.expr()
                }

                self.end();

                if self.cursor == at || !self.eat(TokenKind::Comma) || self.at(TokenKind::RightParen) {
                    break;
                }
            }
        }

        self.expect(TokenKind::RightParen);

        self.end()
    }

    fn clause(&mut self, invariant: bool) {
        self.start(K::Contract);

        if invariant || !self.eat(TokenKind::Ensures) {
            self.eat(TokenKind::Static);

            self.expect(TokenKind::Requires)
        }

        self.expect(TokenKind::LeftParen);
        self.list(TokenKind::RightParen, false, Self::expr);

        self.end()
    }

    pub fn contracts(&mut self, invariant: bool) {
        loop {
            match self.token() {
                TokenKind::Requires | TokenKind::Static => self.clause(invariant),
                TokenKind::Ensures if !invariant => self.clause(false),
                TokenKind::When if !invariant => {
                    self.start(K::Guard);
                    self.bump();
                    self.expect(TokenKind::LeftParen);
                    self.expr();
                    self.expect(TokenKind::RightParen);
                    self.expect(TokenKind::LeftBrace);

                    if !matches!(self.token(), TokenKind::Static | TokenKind::Requires | TokenKind::Ensures) {
                        self.missing(ExpectedSyntax::Obligation)
                    }

                    while matches!(self.token(), TokenKind::Static | TokenKind::Requires | TokenKind::Ensures) {
                        self.clause(false)
                    }

                    self.expect(TokenKind::RightBrace);

                    self.end()
                }
                _ => break,
            }
        }
    }

    pub fn fields(&mut self, methods: bool) {
        self.expect(TokenKind::LeftBrace);

        if self.at(TokenKind::RightBrace) {
            self.missing(ExpectedSyntax::Field)
        }

        while !self.at(TokenKind::RightBrace) && !self.eof() {
            let at = self.cursor;

            if methods && matches!(self.token(), TokenKind::Func | TokenKind::Static) {
                self.start(K::Method);
                self.eat(TokenKind::Static);
                self.expect(TokenKind::Func);
                self.id();
                self.generics();
                self.function_tail(K::Method);
                self.end();
                self.progress(at);
                continue;
            }

            self.start(K::Field);
            self.id();
            self.expect(TokenKind::Colon);
            self.ty();
            self.expect(TokenKind::Semicolon);
            self.end();

            self.progress(at)
        }

        self.expect(TokenKind::RightBrace)
    }

    pub fn text_reference(&mut self) {
        if !self.eat(TokenKind::String) {
            self.path()
        }
    }

    pub fn premise(&mut self) {
        self.start(K::Premise);

        while self.at(TokenKind::At) {
            self.start(K::Metadata);
            self.bump();
            self.id();
            self.expect(TokenKind::LeftParen);

            if self.token().is_integer() {
                self.bump()
            } else if self.at(TokenKind::String) || self.token().is_identifier() {
                self.text_reference()
            } else {
                self.missing(ExpectedSyntax::MetadataLiteral)
            }

            self.expect(TokenKind::RightParen);

            self.end()
        }

        if matches!(
            self.token(),
            TokenKind::Initial
                | TokenKind::Institutional
                | TokenKind::Behavioural
                | TokenKind::Scenario
                | TokenKind::Observation
        ) {
            self.bump()
        }

        self.expect(TokenKind::Premise);
        self.id();
        self.expect(TokenKind::Assign);
        self.expr();
        self.expect(TokenKind::Semicolon);

        self.end()
    }
}
