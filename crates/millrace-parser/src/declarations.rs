use crate::parser::Parser;
use millrace_syntax::Kind as K;
impl Parser<'_> {
    pub fn declaration(&mut self) {
        let kind = match self.text() {
            "dim" => K::Dimension,
            "unit" => K::Unit,
            "qty" => K::Quantity,
            "axis" => K::Axis,
            "alias" => K::Alias,
            "type" => K::Nominal,
            "opaque" => K::Opaque,
            "const" => K::Constant,
            "func" => K::Function,
            "pred" => K::Predicate,
            "model" => K::Model,
            "event" => K::Event,
            "mechanism" => K::Mechanism,
            "scenario" => K::Scenario,
            "expt" => K::Experiment,
            "query" => K::Query,
            "hyp" => K::Hypothesis,
            _ => {
                self.missing("declaration");
                self.skip();
                return;
            }
        };
        self.start(kind);
        self.bump();
        if kind == K::Opaque {
            self.expect("type")
        }
        self.id();
        if matches!(
            kind,
            K::Alias | K::Nominal | K::Opaque | K::Unit | K::Quantity | K::Function | K::Predicate
        ) {
            self.generics()
        }
        match kind {
            K::Unit => {
                self.expect(":");
                self.path();
                if self.eat("(") {
                    self.want(K::Integer, "scale");
                    self.expect(")")
                }
                self.expect(";")
            }
            K::Axis => {
                self.expect("=");
                self.expect("{");
                self.list("}", false, Self::ty);
                self.expect(";")
            }
            K::Alias | K::Quantity => {
                self.expect("=");
                self.ty();
                if kind == K::Quantity {
                    self.contracts(true)
                }
                self.expect(";")
            }
            K::Nominal => {
                if self.eat("=") {
                    self.ty();
                    self.contracts(true);
                    self.expect(";")
                } else {
                    self.contracts(true);
                    self.fields()
                }
            }
            K::Event => self.fields(),
            K::Constant => self.constant_tail(),
            K::Function | K::Predicate => {
                self.params(true);
                if kind == K::Function {
                    self.expect("->");
                    self.ty();
                    self.contracts(false)
                }
                if kind == K::Function && self.at("{") {
                    self.block()
                } else {
                    self.expect("=");
                    self.expr();
                    self.expect(";")
                }
            }
            K::Dimension | K::Opaque => self.expect(";"),
            _ => {
                self.contracts(false);
                self.expect("{");
                while !self.eof() && !self.at("}") {
                    if matches!(
                        self.text(),
                        "export" | "expt" | "hyp" | "query" | "func" | "event" | "mechanism"
                    ) || (self.at("model") && self.kind() == K::Keyword && self.next_is("{"))
                    {
                        break;
                    }
                    let at = self.cursor;
                    self.item(kind);
                    self.progress(at)
                }
                self.expect("}");
            }
        }
        self.end()
    }
    fn constant_tail(&mut self) {
        self.expect(":");
        self.ty();
        self.expect("=");
        self.expr();
        self.expect(";")
    }
    fn item(&mut self, parent: K) {
        let model = matches!(parent, K::Model | K::Mechanism);
        let study = !model && parent != K::Scenario;
        let kind = match self.text() {
            "premise" | "initial" | "scenario" | "observation" | "behavioural"
            | "institutional" | "@" => {
                self.premise();
                return;
            }
            "def" => K::Definition,
            "model" => K::Instance,
            "in" if model => K::Input,
            "param" if model => K::ParameterPort,
            "obs" if model => K::Observation,
            "out" if model => K::Output,
            "const" if model => K::Constant,
            "state" if model => K::State,
            "driver" if model => K::Driver,
            "on" if parent == K::Mechanism => K::Trigger,
            "at" if parent == K::Mechanism => K::Schedule,
            "check" | "transfer" | "next" if parent == K::Mechanism => {
                self.effect();
                return;
            }
            "using" if !model => K::Import,
            "bind" if !model => K::Binding,
            "domain" if study => K::Domain,
            "intervene" if study => K::Intervention,
            "given" if study => K::Given,
            "expect" if study => K::Expect,
            "candidate" if study => K::Candidate,
            "target" if study => K::Target,
            "record" if study => K::Record,
            "derive" if study => K::Derive,
            "prove" if study => K::Prove,
            "find" if study => K::Find,
            "explain" if study => K::Explain,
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
                self.expect("=");
                self.expr()
            }
            K::Instance | K::Trigger | K::Driver => {
                self.id();
                self.expect(":");
                self.path();
                if kind == K::Driver {
                    self.arguments()
                }
            }
            K::Input | K::ParameterPort | K::Observation | K::Output => {
                self.id();
                self.expect(":");
                self.ty();
                if matches!(kind, K::ParameterPort | K::Output) && self.eat("=") {
                    self.expr()
                }
                if kind == K::Output {
                    self.contracts(false)
                }
                if kind == K::Observation && self.eat("from") {
                    self.path();
                    if self.eat("delay") {
                        self.want(K::Integer, "duration");
                        if matches!(self.text(), "seconds" | "minutes" | "hours") {
                            self.bump()
                        } else {
                            self.missing("duration unit")
                        }
                    }
                }
            }
            K::Constant | K::State => {
                self.id();
                self.constant_tail()
            }
            K::Schedule => {
                self.want(K::Clock, "HH:MM");
                self.expect("{");
                if self.at("}") {
                    self.missing("effect")
                }
                while !self.eof() && !self.at("}") {
                    self.effect()
                }
                self.expect("}")
            }
            K::Import | K::Candidate | K::Record | K::Derive => self.path(),
            K::Binding => {
                self.path();
                self.expect("=");
                self.expr()
            }
            K::Domain => {
                self.path();
                self.expect("in");
                if self.eat("{") {
                    self.list("}", false, Self::expr)
                } else {
                    self.expr();
                    self.range()
                }
            }
            K::Intervention => {
                self.path();
                self.expect("{");
                for _ in 0..2 {
                    self.start(K::Arm);
                    if !self.eat("baseline") {
                        self.expect("treatment")
                    }
                    self.expect("=");
                    self.expr();
                    self.expect(";");
                    self.end()
                }
                self.expect("}")
            }
            K::Given | K::Expect | K::Target => self.expr(),
            K::Find => {
                if self.eat("minimal") {
                    self.expect("supports")
                } else {
                    self.expect("counterexample")
                }
            }
            K::Explain => {
                if !self.eat("difference") && !self.eat("derivation") {
                    self.expect("counterexamples")
                }
            }
            K::Prove => {}
            _ => unreachable!(),
        }
        if !matches!(kind, K::State | K::Constant | K::Schedule | K::Intervention) {
            self.expect(";")
        }
        self.end()
    }
    fn effect(&mut self) {
        match self.text() {
            "check" => {
                self.start(K::Check);
                self.bump();
                self.path()
            }
            "next" => {
                self.start(K::Next);
                self.bump();
                self.id();
                self.expect("=");
                self.expr()
            }
            "transfer" => {
                self.start(K::Transfer);
                self.bump();
                self.expect("(");
                self.list(")", false, |p| {
                    p.start(K::Posting);
                    if !p.eat("from") {
                        p.id()
                    }
                    p.expect("=");
                    p.expr();
                    p.end()
                })
            }
            _ => {
                self.skip();
                return;
            }
        }
        self.expect(";");
        self.end()
    }
}
