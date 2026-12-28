use crate::parser::Parser;
use millrace_diagnostics::ExpectedSyntax;
use millrace_syntax::Kind as K;
use millrace_syntax::TokenKind;

impl Parser<'_> {
    pub fn declaration(&mut self) {
        let kind = match self.token() {
            TokenKind::Dim => K::Dimension,
            TokenKind::Unit => K::Unit,
            TokenKind::Qty => K::Quantity,
            TokenKind::SpaceKeyword => K::CoordinateSpace,
            TokenKind::Dataset => K::Dataset,
            TokenKind::Mapping => K::Mapping,
            TokenKind::Point => K::Point,
            TokenKind::Enum => K::Enum,
            TokenKind::Alias => K::Alias,
            TokenKind::Type => K::Nominal,
            TokenKind::Opaque => K::Opaque,
            TokenKind::Const if self.follows_name(TokenKind::Assign) => K::TextConstant,
            TokenKind::Const => K::Constant,
            TokenKind::Func => K::Function,
            TokenKind::Predicate => K::Predicate,
            TokenKind::Model => K::Model,
            TokenKind::Event => K::Event,
            TokenKind::Actor => K::Actor,
            TokenKind::Mechanism => K::Mechanism,
            TokenKind::Scenario => K::Scenario,
            TokenKind::Expt => K::Experiment,
            TokenKind::Query => K::Query,
            TokenKind::Hyp => K::Hypothesis,
            _ => {
                self.missing(ExpectedSyntax::Declaration);
                self.skip();
                return;
            }
        };

        self.start(kind);
        self.bump();

        if kind == K::Opaque {
            self.expect(TokenKind::Type)
        }

        self.id();

        if matches!(
            kind,
            K::Dataset
                | K::Alias
                | K::Point
                | K::Nominal
                | K::Opaque
                | K::Unit
                | K::Quantity
                | K::Function
                | K::Predicate
        ) {
            self.generics()
        }

        match kind {
            K::Unit => {
                self.expect(TokenKind::Colon);
                self.path();

                if self.eat(TokenKind::LeftParen) {
                    self.expect(TokenKind::Integer);

                    self.expect(TokenKind::RightParen)
                }

                self.expect(TokenKind::Semicolon)
            }
            K::Enum => {
                self.expect(TokenKind::LeftBrace);

                if !self.token().is_identifier() {
                    self.missing(ExpectedSyntax::Identifier);
                }

                while self.token().is_identifier() {
                    self.start(K::Variant);
                    self.id();
                    self.expect(TokenKind::Semicolon);
                    self.end();
                }

                self.expect(TokenKind::RightBrace)
            }
            K::Point => {
                self.expect(TokenKind::Colon);
                self.ty();

                self.expect(TokenKind::Semicolon)
            }
            K::CoordinateSpace => {
                self.expect(TokenKind::Assign);

                if self.eat(TokenKind::LeftBrace) {
                    self.list(TokenKind::RightBrace, false, Self::ty);
                } else {
                    self.expect(TokenKind::Integer);
                }

                self.expect(TokenKind::Semicolon)
            }
            K::Alias | K::Quantity => {
                if kind == K::Quantity {
                    self.contracts(true);
                }

                self.expect(TokenKind::Assign);
                self.ty();

                self.expect(TokenKind::Semicolon)
            }
            K::Nominal => {
                self.contracts(true);

                if self.eat(TokenKind::Assign) {
                    self.ty();

                    self.expect(TokenKind::Semicolon)
                } else {
                    self.fields(true)
                }
            }
            K::Dataset | K::Mapping => {
                self.expect(TokenKind::Colon);
                self.ty();

                if kind == K::Mapping && self.eat(TokenKind::Arrow) {
                    self.ty();

                    self.operation_mapping()
                } else {
                    self.data_fields(kind == K::Dataset)
                }
            }
            K::Event => self.fields(false),
            K::TextConstant => {
                self.expect(TokenKind::Assign);
                self.text_reference();

                while self.eat(TokenKind::Plus) {
                    self.text_reference();
                }

                self.expect(TokenKind::Semicolon)
            }
            K::Constant => self.constant_tail(),
            K::Function | K::Predicate => self.function_tail(kind),
            K::Dimension | K::Opaque => self.expect(TokenKind::Semicolon),
            _ => {
                self.contracts(false);
                self.expect(TokenKind::LeftBrace);

                while !self.eof() && !self.at(TokenKind::RightBrace) {
                    if matches!(
                        self.token(),
                        TokenKind::Export
                            | TokenKind::Expt
                            | TokenKind::Hyp
                            | TokenKind::Query
                            | TokenKind::Func
                            | TokenKind::Event
                            | TokenKind::Mechanism
                    ) || (self.at(TokenKind::Model) && self.next_is(TokenKind::LeftBrace))
                    {
                        break;
                    }

                    let at = self.cursor;

                    self.item(kind);

                    self.progress(at)
                }

                self.expect(TokenKind::RightBrace);
            }
        }

        self.end()
    }

    fn constant_tail(&mut self) {
        self.expect(TokenKind::Colon);
        self.ty();
        self.expect(TokenKind::Assign);
        self.expr();

        self.expect(TokenKind::Semicolon)
    }

    fn item(&mut self, parent: K) {
        let model = matches!(parent, K::Model | K::Mechanism);
        let actor = parent == K::Actor;
        let study = !model && !actor && parent != K::Scenario;

        let kind = match self.token() {
            TokenKind::Premise
            | TokenKind::Initial
            | TokenKind::Scenario
            | TokenKind::Observation
            | TokenKind::Behavioural
            | TokenKind::Institutional
            | TokenKind::At
                if !actor =>
            {
                self.premise();
                return;
            }
            TokenKind::Sample if matches!(parent, K::Scenario | K::Experiment) => {
                self.research_sample();
                return;
            }
            TokenKind::Data if matches!(parent, K::Scenario | K::Experiment) => {
                self.data_source();
                return;
            }
            TokenKind::Def => K::Definition,
            TokenKind::Model if !actor => K::Instance,
            TokenKind::Link if parent == K::Scenario => K::Link,
            TokenKind::Start if parent == K::Scenario => K::Start,
            TokenKind::Actor if parent == K::Scenario => K::Owner,
            TokenKind::Pop if parent == K::Scenario => K::Population,
            TokenKind::Process if parent == K::Mechanism => K::Process,
            TokenKind::Sample if actor || matches!(parent, K::Effects | K::Model) => K::Sample,
            TokenKind::Role if actor => K::Role,
            TokenKind::Res if actor => K::Resource,
            TokenKind::Out
                if parent == K::Mechanism && (self.next_is(TokenKind::Event) || self.next_is(TokenKind::Command)) =>
            {
                K::EventOutput
            }
            TokenKind::In if model || actor => K::Input,
            TokenKind::Param if model || actor => K::ParameterPort,
            TokenKind::Obs if model => K::Observation,
            TokenKind::Out if model => K::Output,
            TokenKind::Const if model || actor => K::Constant,
            TokenKind::State if model => K::State,
            TokenKind::Driver if model => K::Driver,
            TokenKind::On if parent == K::Mechanism && self.follows_name(TokenKind::From) => K::Occurrence,
            TokenKind::Every if parent == K::Mechanism => K::Periodic,
            TokenKind::On if parent == K::Mechanism => K::Trigger,
            TokenKind::AtKeyword if parent == K::Mechanism => K::Schedule,
            TokenKind::Next if parent == K::Model => {
                self.effect();
                return;
            }
            TokenKind::Check | TokenKind::Transfer | TokenKind::Next if parent == K::Mechanism => {
                self.effect();
                return;
            }
            TokenKind::Using if !model && !actor => K::Import,
            TokenKind::Bind if !model && !actor => K::Binding,
            TokenKind::Domain if study => K::Domain,
            TokenKind::Intervene if study => K::Intervention,
            TokenKind::Substitute if parent == K::Experiment => K::Substitution,
            TokenKind::Given if study => K::Given,
            TokenKind::Expect if study => K::Expect,
            TokenKind::Candidate if study => K::Candidate,
            TokenKind::Target if study => K::Target,
            TokenKind::Record if study => K::Record,
            TokenKind::Derive if study => K::Derive,
            TokenKind::Prove if study => K::Prove,
            TokenKind::Find if study => K::Find,
            TokenKind::Explain if study => K::Explain,
            _ => {
                self.skip();
                return;
            }
        };

        self.start(kind);
        self.bump();

        match kind {
            K::Definition => {
                self.id();
                self.annotation();
                self.contracts(false);
                self.expect(TokenKind::Assign);

                self.expr()
            }
            K::Link => {
                self.id();
                self.expect(TokenKind::Colon);
                self.path();
                self.expect(TokenKind::Arrow);
                self.path();

                if self.eat(TokenKind::Delay) {
                    self.duration()
                }
            }
            K::Start => {
                self.path();
                self.expect(TokenKind::Assign);

                self.expr()
            }
            K::Occurrence => {
                self.id();
                self.expect(TokenKind::From);
                self.path();
                self.contracts(false);
                self.nested(Self::effects);
            }
            K::Periodic => {
                self.duration();

                if self.eat(TokenKind::After) {
                    self.duration()
                }

                self.contracts(false);
                self.nested(Self::effects);
            }
            K::Sample | K::Process => {
                self.id();
                self.expect(TokenKind::Colon);

                if kind == K::Sample {
                    self.ty();
                    self.expect(TokenKind::Assign);
                }

                self.path();
                self.arguments();

                if self.eat(TokenKind::Shared) {
                    self.path()
                } else {
                    self.expect(TokenKind::Independent)
                }
            }
            K::Owner | K::Population | K::Role => {
                self.id();
                self.expect(TokenKind::Colon);
                self.path();

                if self.at(TokenKind::LeftParen) {
                    self.arguments()
                }

                if kind == K::Population {
                    self.expect(TokenKind::Count);

                    self.expr()
                }
            }
            K::EventOutput => {
                self.bump();
                self.id();
                self.expect(TokenKind::Colon);

                self.ty()
            }
            K::Instance | K::Trigger | K::Driver => {
                self.id();
                self.expect(TokenKind::Colon);
                self.path();

                if kind == K::Trigger && !self.at(TokenKind::Semicolon) {
                    self.contracts(false);
                    self.nested(Self::effects);
                    self.end();
                    return;
                }

                if kind == K::Driver
                    || kind == K::Instance && (model || parent == K::Effects) && self.at(TokenKind::LeftParen)
                {
                    self.argument_list(kind == K::Instance)
                }
            }
            K::Input | K::ParameterPort | K::Observation | K::Output => {
                self.id();
                self.expect(TokenKind::Colon);
                self.ty();

                if kind == K::Output {
                    self.contracts(false);
                }

                if matches!(kind, K::ParameterPort | K::Output) && self.eat(TokenKind::Assign) {
                    self.expr()
                }

                if kind == K::Observation && self.eat(TokenKind::From) {
                    self.path();

                    if self.eat(TokenKind::Delay) {
                        self.duration()
                    }
                }
            }
            K::Constant | K::State | K::Resource => {
                self.id();

                self.constant_tail()
            }
            K::Schedule => {
                self.expect(TokenKind::Clock);
                self.contracts(false);
                self.nested(Self::effects);
            }
            K::Import | K::Candidate | K::Derive => self.path(),
            K::Record => {
                self.path();

                if parent == K::Experiment && self.eat(TokenKind::Assign) {
                    self.expr()
                } else if self.eat(TokenKind::Every) {
                    self.duration()
                }
            }
            K::Binding => {
                self.path();
                self.expect(TokenKind::Assign);

                self.expr()
            }
            K::Domain => {
                self.path();
                self.expect(TokenKind::In);

                if self.eat(TokenKind::LeftBrace) {
                    self.list(TokenKind::RightBrace, false, Self::expr)
                } else {
                    self.expr();

                    self.range::<true>()
                }
            }
            K::Substitution => {
                self.path();
                self.expect(TokenKind::Assign);

                self.path()
            }
            K::Intervention => {
                self.path();

                if parent == K::Experiment && self.eat(TokenKind::Assign) {
                    self.expr();
                    self.expect(TokenKind::Semicolon);
                    self.end();
                    return;
                }

                self.expect(TokenKind::LeftBrace);

                for _ in 0..2 {
                    self.start(K::Arm);

                    if !self.eat(TokenKind::Baseline) {
                        self.expect(TokenKind::Treatment)
                    }

                    self.expect(TokenKind::Assign);
                    self.expr();
                    self.expect(TokenKind::Semicolon);

                    self.end()
                }

                self.expect(TokenKind::RightBrace)
            }
            K::Given | K::Expect | K::Target => self.expr(),
            K::Find => {
                if self.eat(TokenKind::Minimal) {
                    self.expect(TokenKind::Supports)
                } else {
                    self.expect(TokenKind::Counterexample)
                }
            }
            K::Explain => {
                if !self.eat(TokenKind::Difference) && !self.eat(TokenKind::Derivation) {
                    self.expect(TokenKind::Counterexamples)
                }
            }
            K::Prove => {}
            _ => unreachable!(),
        }

        if !matches!(
            kind,
            K::State | K::Constant | K::Resource | K::Schedule | K::Periodic | K::Occurrence | K::Intervention
        ) {
            self.expect(TokenKind::Semicolon)
        }

        self.end()
    }

    fn duration(&mut self) {
        self.expect(TokenKind::Integer);

        if self.token().nanos_per_unit().is_some() {
            self.bump()
        } else {
            self.missing(ExpectedSyntax::DurationUnit)
        }
    }

    fn effects(&mut self) {
        self.start(K::Effects);
        self.expect(TokenKind::LeftBrace);

        if self.at(TokenKind::RightBrace) {
            self.missing(ExpectedSyntax::Effect)
        }

        while !self.eof() && !self.at(TokenKind::RightBrace) {
            let start = self.cursor;

            match self.token() {
                TokenKind::When => {
                    self.start(K::When);
                    self.bump();
                    self.expect(TokenKind::LeftParen);
                    self.expr();
                    self.expect(TokenKind::RightParen);
                    self.nested(Self::effects);

                    self.end()
                }
                TokenKind::Def | TokenKind::Sample | TokenKind::Model => self.item(K::Effects),
                TokenKind::Send => {
                    self.start(K::Send);
                    self.bump();
                    self.id();
                    self.expect(TokenKind::Assign);
                    self.expr();
                    self.expect(TokenKind::Semicolon);

                    self.end()
                }
                _ => self.effect(),
            }

            self.progress(start)
        }

        self.expect(TokenKind::RightBrace);

        self.end()
    }

    fn effect(&mut self) {
        match self.token() {
            TokenKind::Check => {
                self.start(K::Check);
                self.bump();

                self.path()
            }
            TokenKind::Advance => {
                self.start(K::Advance);
                self.bump();

                self.id()
            }
            TokenKind::Next => {
                self.start(K::Next);
                self.bump();
                self.id();
                self.expect(TokenKind::Assign);

                self.expr()
            }
            TokenKind::Transfer => {
                self.start(K::Transfer);
                self.bump();
                self.expect(TokenKind::LeftParen);

                self.list(TokenKind::RightParen, false, |p| {
                    p.start(K::Posting);

                    if !p.eat(TokenKind::From) {
                        p.id()
                    }

                    p.expect(TokenKind::Assign);
                    p.expr();

                    p.end()
                })
            }
            _ => {
                self.skip();
                return;
            }
        }

        self.expect(TokenKind::Semicolon);

        self.end()
    }

    pub(super) fn function_tail(&mut self, kind: K) {
        self.params(true);

        if kind != K::Predicate {
            self.expect(TokenKind::Arrow);
            self.ty();

            if kind == K::Function && self.at(TokenKind::Uses) {
                self.start(K::Uses);
                self.bump();
                self.expect(TokenKind::LeftParen);

                self.list(TokenKind::RightParen, false, |p| {
                    p.start(K::Innovation);
                    p.id();
                    p.expect(TokenKind::Assign);
                    p.path();
                    p.arguments();
                    p.end();
                });

                self.end();
            }

            self.contracts(false)
        }

        if kind != K::Predicate && self.at(TokenKind::LeftBrace) {
            self.block()
        } else {
            self.expect(TokenKind::Assign);
            self.expr();

            self.expect(TokenKind::Semicolon)
        }
    }
}
