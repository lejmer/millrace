use crate::parser::Parser;
use millrace_syntax::{Kind as K, TokenKind as T};

impl Parser<'_> {
    pub fn operation_mapping(&mut self) {
        self.expect(T::LeftBrace);

        while !self.at(T::RightBrace) && !self.eof() {
            let at = self.cursor;

            self.start(K::OperationMap);

            match self.token() {
                T::Plus
                | T::Minus
                | T::Star
                | T::Slash
                | T::Power
                | T::At
                | T::Solve
                | T::Not
                | T::Less
                | T::Greater
                | T::LessEqual
                | T::GreaterEqual
                | T::Equal
                | T::NotEqual
                | T::Transpose => self.bump(),
                _ => {
                    self.eat(T::Sample);
                    self.path();
                }
            }

            self.expect(T::Colon);
            self.path();
            self.expect(T::Semicolon);
            self.end();
            self.progress(at);
        }

        self.expect(T::RightBrace)
    }

    pub fn data_fields(&mut self, schema: bool) {
        self.expect(T::LeftBrace);

        while !self.at(T::RightBrace) && !self.eof() {
            let at = self.cursor;

            self.start(if schema {
                K::DataRole
            } else {
                K::ColumnMap
            });

            if schema {
                if matches!(self.token(), T::Key | T::Time | T::Available | T::Revision) {
                    self.bump();
                } else {
                    self.expect(T::Key);
                }
            }

            self.id();
            self.expect(T::Colon);

            if schema {
                self.ty();
            } else if self.token().is_integer() || self.at(T::Minus) {
                self.eat(T::Minus);
                self.expect(T::Integer);
            } else {
                self.text_reference();

                if self.eat(T::Via) {
                    self.path();
                }
            }

            self.expect(T::Semicolon);
            self.end();
            self.progress(at);
        }

        self.expect(T::RightBrace)
    }

    pub fn research_sample(&mut self) {
        self.start(K::ResearchSample);
        self.bump();
        self.id();
        self.contracts(false);
        self.expect(T::LeftBrace);

        while !self.at(T::RightBrace) && !self.eof() {
            let at = self.cursor;

            self.start(K::Partition);
            self.id();
            self.expect(T::Colon);
            self.id();
            self.expect(T::Assign);
            self.expr();
            self.expect(T::Semicolon);
            self.end();
            self.progress(at);
        }

        self.expect(T::RightBrace);

        self.end()
    }

    pub fn data_source(&mut self) {
        self.start(K::Data);
        self.bump();
        self.id();
        self.expect(T::Colon);
        self.ty();
        self.expect(T::Assign);

        self.start(K::Provider);
        self.path();
        self.expect(T::LeftParen);
        self.text_reference();

        if self.eat(T::Comma) && !self.at(T::RightParen) {
            self.start(K::Argument);
            self.id();
            self.expect(T::Assign);
            self.expr();
            self.end();
            self.eat(T::Comma);
        }

        self.expect(T::RightParen);
        self.end();

        if self.at(T::LeftBrace) {
            self.data_fields(false);
        } else {
            if self.eat(T::Via) {
                self.path();
            }

            self.expect(T::Semicolon);
        }

        self.end()
    }
}
