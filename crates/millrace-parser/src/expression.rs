use crate::parser::Parser;
use millrace_diagnostics::ExpectedSyntax;
use millrace_syntax::Kind as K;
use millrace_syntax::TokenKind;

impl Parser<'_> {
    pub fn expr(&mut self) {
        self.nested(Self::expression::<true>)
    }

    // In a control-flow header a bare brace opens the statement body.
    // Parentheses, indexing and argument lists delimit ordinary expressions.
    fn header(&mut self) {
        self.nested(Self::expression::<false>)
    }

    fn expression<const INITIALIZER: bool>(&mut self) {
        if self.at(TokenKind::If) {
            self.start(K::Conditional);
            self.bump();
            self.expr();
            self.expect(TokenKind::Then);
            self.expr();
            self.expect(TokenKind::Else);
            self.nested(Self::expression::<INITIALIZER>);

            self.end()
        } else {
            self.infix::<INITIALIZER>(0)
        }
    }

    fn infix<const INITIALIZER: bool>(&mut self, level: usize) {
        const LEVELS: [(K, &[TokenKind]); 5] = [
            (K::Or, &[TokenKind::Or]),
            (K::And, &[TokenKind::And]),
            (
                K::Compare,
                &[
                    TokenKind::Equal,
                    TokenKind::NotEqual,
                    TokenKind::Less,
                    TokenKind::Greater,
                    TokenKind::LessEqual,
                    TokenKind::GreaterEqual,
                ],
            ),
            (K::Sum, &[TokenKind::Plus, TokenKind::Minus]),
            (
                K::Product,
                &[
                    TokenKind::Star,
                    TokenKind::Slash,
                    TokenKind::At,
                    TokenKind::Solve,
                ],
            ),
        ];

        let Some(&(kind, ops)) = LEVELS.get(level) else {
            self.prefix::<INITIALIZER>();
            return;
        };

        self.start(kind);
        self.infix::<INITIALIZER>(level + 1);

        while ops.contains(&self.token()) {
            self.bump();
            self.infix::<INITIALIZER>(level + 1);

            if kind == K::Compare {
                break;
            }
        }

        self.end();
    }

    fn prefix<const INITIALIZER: bool>(&mut self) {
        if matches!(self.token(), TokenKind::Minus | TokenKind::Not) {
            self.start(K::Unary);
            self.bump();
            self.nested(Self::prefix::<INITIALIZER>);

            self.end()
        } else {
            self.start(K::Power);
            self.postfix(INITIALIZER);

            if self.eat(TokenKind::Power) {
                self.nested(Self::prefix::<INITIALIZER>)
            }

            self.end()
        }
    }

    fn postfix(&mut self, initializer: bool) {
        self.start(K::Postfix);

        let mut named = self.token().is_identifier();
        let mut path = named;

        match self.token() {
            TokenKind::Lambda => {
                self.start(K::Lambda);
                self.bump();
                self.params(false);
                self.expect(TokenKind::Arrow);
                self.ty();
                self.contracts(false);
                self.block();
                self.end();
            }
            TokenKind::Match => self.match_value(),
            TokenKind::LeftBrace => {
                self.start(K::BlockExpression);
                self.block();

                self.end()
            }
            TokenKind::LeftParen => {
                self.start(K::Group);
                self.bump();
                self.expr();
                self.expect(TokenKind::RightParen);

                self.end()
            }
            TokenKind::LeftBracket => {
                self.start(K::Sequence);
                self.bump();
                self.list(TokenKind::RightBracket, true, Self::expr);

                self.end()
            }
            TokenKind::String
            | TokenKind::NoneLiteral
            | TokenKind::Clock
            | TokenKind::Result
            | TokenKind::True
            | TokenKind::False
            | TokenKind::Baseline
            | TokenKind::Treatment => self.bump(),
            _ if self.token().is_integer() && self.next_is_duration_unit() => {
                self.start(K::DurationLiteral);
                self.bump();
                self.bump();

                self.end()
            }
            _ if self.token().is_identifier() || self.token().is_integer() || self.at(TokenKind::Decimal) => {
                self.bump()
            }
            _ => self.missing(ExpectedSyntax::Expression),
        }

        loop {
            match self.token() {
                TokenKind::Via => {
                    self.start(K::Interpret);
                    self.bump();
                    self.path();
                    self.end();
                    path = false;
                    named = false;
                }
                TokenKind::Dot => {
                    named = true;
                    self.start(K::Member);
                    self.bump();

                    if !self.eat(TokenKind::Bind) && !self.eat(TokenKind::Result) {
                        self.id();
                    }

                    self.end()
                }
                TokenKind::LeftBracket => {
                    path = false;
                    named = false;
                    self.start(K::Index);
                    self.bump();
                    self.expr();

                    if self.eat(TokenKind::Comma) {
                        self.expr()
                    }

                    self.expect(TokenKind::RightBracket);

                    self.end()
                }
                TokenKind::Question => {
                    path = false;
                    named = false;
                    self.start(K::Propagate);
                    self.bump();

                    self.end()
                }
                TokenKind::Transpose => {
                    path = false;
                    named = false;
                    self.start(K::Transpose);
                    self.bump();

                    self.end()
                }
                TokenKind::Less if named && self.specialise() => named = false,
                TokenKind::LeftBrace if initializer && path => {
                    path = false;
                    named = false;

                    self.initializer()
                }
                TokenKind::LeftParen => {
                    path = false;
                    named = false;

                    self.arguments()
                }
                _ => break,
            }
        }

        self.end()
    }

    fn match_value(&mut self) {
        self.start(K::Match);
        self.bump();
        self.header();
        self.expect(TokenKind::LeftBrace);

        if !self.at(TokenKind::Case) {
            self.expect(TokenKind::Case);
        }

        while self.at(TokenKind::Case) {
            self.start(K::Case);
            self.bump();
            self.start(K::Pattern);
            self.eat(TokenKind::Question);

            match self.token() {
                TokenKind::NoneLiteral | TokenKind::True | TokenKind::False | TokenKind::Wildcard => self.bump(),
                _ => self.path(),
            }

            self.end();

            if self.eat(TokenKind::When) {
                self.header();
            }

            self.block();
            self.end();
        }

        self.expect(TokenKind::RightBrace);

        self.end()
    }

    fn initializer(&mut self) {
        self.start(K::Initializer);
        self.bump();

        self.list(TokenKind::RightBrace, true, |p| {
            p.start(K::Argument);
            p.id();
            p.expect(TokenKind::Assign);
            p.expr();

            p.end()
        });

        self.end()
    }

    pub fn arguments(&mut self) {
        self.argument_list(false)
    }

    pub fn argument_list(&mut self, holes: bool) {
        self.start(K::Arguments);
        self.expect(TokenKind::LeftParen);

        self.list(TokenKind::RightParen, true, |p| {
            p.start(K::Argument);

            if p.token().is_identifier() && p.next_is(TokenKind::Assign) {
                p.bump();

                p.bump();

                if holes && p.eat(TokenKind::Wildcard) {
                    p.end();
                    return;
                }
            }

            p.expr();

            p.end()
        });

        self.end()
    }

    pub fn range<const INITIALIZER: bool>(&mut self) {
        self.start(K::Range);

        if !self.eat(TokenKind::Range) {
            self.expect(TokenKind::RangeInclusive)
        }

        self.nested(Self::expression::<INITIALIZER>);

        self.end()
    }

    pub fn block(&mut self) {
        self.nested(Self::body)
    }

    fn body(&mut self) {
        self.start(K::Block);
        self.expect(TokenKind::LeftBrace);

        while !self.eof() && !self.at(TokenKind::RightBrace) {
            let at = self.cursor;

            match self.token() {
                keyword @ (TokenKind::Return | TokenKind::Yield) => {
                    self.start(if keyword == TokenKind::Yield {
                        K::Yield
                    } else {
                        K::Return
                    });

                    self.bump();
                    self.expr();
                    self.expect(TokenKind::Semicolon);

                    self.end()
                }
                TokenKind::Let => {
                    self.start(K::Let);
                    self.bump();
                    self.eat(TokenKind::Mut);
                    self.id();
                    self.annotation();
                    self.expect(TokenKind::Assign);
                    self.expr();
                    self.expect(TokenKind::Semicolon);

                    self.end()
                }
                TokenKind::If => self.branch(),
                TokenKind::For => {
                    self.start(K::Loop);
                    self.bump();
                    self.id();
                    self.expect(TokenKind::In);
                    self.header();

                    if matches!(self.token(), TokenKind::Range | TokenKind::RangeInclusive) {
                        self.range::<false>()
                    }

                    self.block();

                    self.end()
                }
                _ if self.token().is_identifier() => {
                    self.start(K::Assign);
                    self.id();

                    if matches!(
                        self.token(),
                        TokenKind::Assign
                            | TokenKind::PlusAssign
                            | TokenKind::MinusAssign
                            | TokenKind::StarAssign
                            | TokenKind::SlashAssign
                            | TokenKind::AtAssign
                            | TokenKind::PowerAssign
                            | TokenKind::SolveAssign
                    ) {
                        self.bump()
                    } else {
                        self.missing(ExpectedSyntax::Assignment)
                    }

                    self.expr();
                    self.expect(TokenKind::Semicolon);

                    self.end()
                }
                _ => self.skip(),
            }

            self.progress(at)
        }

        self.expect(TokenKind::RightBrace);

        self.end()
    }

    fn branch(&mut self) {
        self.start(K::If);
        self.bump();
        self.header();
        self.block();

        if self.eat(TokenKind::Else) {
            if self.at(TokenKind::If) {
                self.nested(Self::branch)
            } else {
                self.block()
            }
        }

        self.end()
    }
}
