//! Resolve scenario inclusions and bind study references before execution.
use crate::{
    BoundModel, Index,
    index::{issue, path},
    routine::{closed, expr, is_expr, marker, name},
    scalar::Evaluate,
};
use millrace_core::InputId;
use millrace_diagnostics::{DiagnosticCode as Code, Issue, IssueKind as E};
use millrace_expression_ir::{Comparison as C, routine::Data};
use millrace_model_ir::study::{Arm, Candidate, Obligation, Producer, Read, Request, Study, Term, Test};
use millrace_numerics::Number;
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, ScalarValue as V, Symbol, Type as T};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

mod information;
mod observations;

type Checked<T> = Result<T, Issue>;

fn invalid(n: Node<'_>) -> Issue {
    issue(n, E::Existing(Code::InvalidExperiment))
}

fn subject(n: Node<'_>) -> Checked<String> {
    n.child(K::Path).map(path).ok_or_else(|| invalid(n))
}

pub struct Expanded<'a> {
    root: Node<'a>,
    pub model: Symbol,
    instance: String,
    items: Vec<(Symbol, Node<'a>)>,
    inclusions: Vec<(Symbol, SourceSpan)>,
}

pub fn expand<'a>(index: &'a Index, id: Symbol) -> Checked<Expanded<'a>> {
    let root = index.node(&id).expect("indexed study");

    if !matches!(root.kind(), K::Query | K::Experiment | K::Hypothesis) {
        return Err(invalid(root));
    }

    let mut items = vec![];
    let mut inclusions = vec![];
    let mut stack = vec![(id, root)];
    let mut seen = Set::new();
    let mut instance = None;

    while let Some((owner, n)) = stack.pop() {
        for item in n.parts().filter(|x| !x.kind().token()) {
            match item.kind() {
                K::Import | K::Instance => {
                    let sym = index
                        .resolve(&owner.module, &subject(item)?)
                        .ok_or_else(|| issue(item, E::Unknown))?;

                    let decl = index.node(&sym).ok_or_else(|| issue(item, E::Unknown))?;

                    match (item.kind(), decl.kind()) {
                        (K::Instance, K::Model) => {
                            if instance.is_some() {
                                return Err(issue(item, E::Unsupported));
                            }

                            instance = Some((name(item)?.to_string(), sym));
                        }
                        (K::Import, K::Scenario) => {
                            if !seen.insert(sym.clone()) {
                                return Err(issue(item, E::Cycle));
                            }

                            inclusions.push((sym.clone(), item.significant_span()));
                            stack.push((sym, decl));
                        }
                        _ => return Err(invalid(item)),
                    }
                }
                _ => items.push((owner.clone(), item)),
            }
        }
    }

    let (instance, model) = instance.ok_or_else(|| invalid(root))?;

    Ok(Expanded { root, model, instance, items, inclusions })
}

struct Scope<'a, 'b> {
    index: &'a Index,
    model: &'b BoundModel,
    instance: &'b str,
    module: &'b str,
    evaluate: Evaluate,
    paired: bool,
    changed: &'b Set<String>,
}

impl<'a> Scope<'a, '_> {
    fn member<'b>(&self, key: &'b str, at: Node<'a>) -> Checked<&'b str> {
        key.strip_prefix(self.instance)
            .and_then(|s| s.strip_prefix('.'))
            .ok_or_else(|| issue(at, E::Unknown))
    }

    fn port(&self, item: Node<'a>) -> Checked<(InputId, T)> {
        let key = subject(item)?;

        self.model
            .ports
            .get(self.member(&key, item)?)
            .cloned()
            .ok_or_else(|| issue(item, E::Inaccessible))
    }

    fn value(&self, n: Node<'a>, ty: &T) -> Checked<V> {
        let ir = closed(self.index, self.module, n, Some(ty))?;

        if !millrace_type_checker::assignable(ty, &ir.entries[0].result) {
            return Err(issue(n, E::TypeMismatch));
        }

        Ok(match (self.evaluate)(&ir, n.significant_span())? {
            Data::Bool(v) => V::Boolean(v),
            Data::Num(Number::Int(v)) if ty.domain() == Some(Domain::Rational) => {
                V::Ratio { numerator: v, denominator: 1 }
            }
            Data::Num(Number::Int(v)) => V::Integer(v),
            Data::Num(Number::Ratio(q)) => V::Ratio {
                numerator: q.numerator(),
                denominator: q.denominator(),
            },
            _ => return Err(issue(n, E::Unsupported)),
        })
    }

    fn read(&self, key: &str, n: Node<'a>) -> Checked<(Read, T)> {
        let k = self.member(key, n)?;

        if let Some((i, t)) = self.model.ports.get(k) {
            Ok((Read::Port(*i), t.clone()))
        } else if let Some((r, t)) = self.model.outputs.get(k) {
            Ok((Read::Output(*r), t.clone()))
        } else if let Some(&id) = self.model.premise_roots.get(k) {
            Ok((Read::Output(id), T::Bool))
        } else {
            Err(issue(n, E::Unknown))
        }
    }

    fn term(&self, n: Node<'a>, want: Option<&T>) -> Checked<(Term, T)> {
        let key = path(n);

        let (arm, k) = if let Some(k) = key.strip_prefix("baseline.") {
            (Arm::Baseline, k)
        } else if let Some(k) = key.strip_prefix("treatment.") {
            (Arm::Treatment, k)
        } else {
            (Arm::Shared, key.as_str())
        };

        if k.starts_with(self.instance) && k[self.instance.len()..].starts_with('.') {
            let (read, t) = self.read(k, n)?;

            if !self.paired && arm != Arm::Shared
                || self.paired && arm == Arm::Shared && (self.changed.contains(k) || matches!(read, Read::Output(_)))
            {
                return Err(invalid(n));
            }

            Ok((Term { arm, read }, t))
        } else {
            let t = want.cloned().unwrap_or(T::Bool);

            Ok((Term::fixed(self.value(n, &t)?), t))
        }
    }

    fn test(&self, n: Node<'a>) -> Checked<Test> {
        let site = n.significant_span();

        if n.kind() != K::Compare {
            let (left, t) = self.term(n, Some(&T::Bool))?;

            if t != T::Bool {
                return Err(issue(n, E::TypeMismatch));
            }

            return Ok(Test {
                left,
                relation: C::Equal,
                right: Term::fixed(V::Boolean(true)),
                site,
            });
        }

        let mut parts = n.parts();
        let a = parts.next().unwrap();
        let op = parts.next().unwrap();
        let b = parts.next().unwrap();

        let relation = match op.token_kind() {
            Some(Token::Equal) => C::Equal,
            Some(Token::Greater) => C::Greater,
            Some(Token::Less) => C::Less,
            Some(Token::GreaterEqual) => C::AtLeast,
            Some(Token::LessEqual) => C::AtMost,
            _ => return Err(invalid(op)),
        };

        let (left, t) = self.term(a, None)?;

        let (right, u) = self.term(b, Some(&t))?;

        if t != u || t == T::Bool && relation != C::Equal {
            return Err(issue(n, E::TypeMismatch));
        }

        Ok(Test { left, relation, right, site })
    }

    fn producer(&self, n: Node<'a>, t: &T) -> Checked<Producer> {
        Ok(match n.kind() {
            K::Binding => Producer::Fixed(self.value(expr(n)?, t)?),
            K::Domain => {
                if let Some(range) = n.child(K::Range) {
                    if *t == T::Bool {
                        return Err(issue(n, E::TypeMismatch));
                    }

                    Producer::Interval {
                        lo: self.value(expr(n)?, t)?,
                        hi: self.value(expr(range)?, t)?,
                        inclusive: marker(range, Token::RangeInclusive),
                    }
                } else {
                    let mut values = vec![];
                    let mut seen = Set::new();

                    for x in n.parts().filter(|x| is_expr(*x)) {
                        let v = self.value(x, t)?;

                        let key = match v {
                            V::Integer(n) => (n, 1),
                            V::Boolean(b) => (i64::from(b), 1),
                            V::Ratio { numerator, denominator } => (numerator, denominator),
                        };

                        if !seen.insert(key) {
                            return Err(invalid(x));
                        }

                        values.push(v)
                    }

                    Producer::Set(values)
                }
            }
            K::Intervention => {
                let mut arms = [None, None];

                for a in n.parts().filter(|x| x.kind() == K::Arm) {
                    arms[usize::from(marker(a, Token::Treatment))] = Some(self.value(expr(a)?, t)?)
                }

                Producer::Intervention {
                    baseline: arms[0].ok_or_else(|| invalid(n))?,
                    treatment: arms[1].ok_or_else(|| invalid(n))?,
                }
            }
            _ => return Err(invalid(n)),
        })
    }
}

impl<'a> Expanded<'a> {
    pub fn bind(self, index: &'a Index, model: &BoundModel, evaluate: Evaluate) -> Checked<Study> {
        let root = self.root;
        let mut records = vec![];
        let mut filters = vec![];
        let mut guards = vec![];
        let mut requirements = vec![];
        let mut information = vec![];
        let mut candidates = vec![];
        let mut producers = Map::new();
        let mut sources = Map::new();
        let mut target = None;
        let mut request = None;
        let mut explanations = Set::new();
        let mut premises = Map::new();
        let mut changed = Set::new();

        for (owner, n) in &self.items {
            if n.kind() == K::Data {
                let source = crate::data::bind(index, &owner.module, *n, evaluate)?;

                if sources.insert(source.name.clone(), std::sync::Arc::new(source)).is_some() {
                    return Err(issue(*n, E::Duplicate));
                }
            }

            if n.kind() == K::Intervention {
                changed.insert(subject(*n)?);
            }

            if n.kind() == K::Premise && premises.insert(name(*n)?, (owner, *n)).is_some() {
                return Err(issue(*n, E::Duplicate));
            }
        }

        let mut samples = crate::samples::Samples::new();

        for (owner, n) in &self.items {
            if n.kind() == K::ResearchSample {
                crate::samples::Context { index, module: &owner.module, evaluate }.bind(*n, &sources, &mut samples)?;
            }
        }

        let form = root.kind();
        let paired = !changed.is_empty();

        if form == K::Query && paired {
            return Err(invalid(root));
        }

        let mut unique = Set::new();

        for (owner, n) in &self.items {
            let n = *n;

            let scope = Scope {
                index,
                model,
                instance: &self.instance,
                module: &owner.module,
                evaluate,
                paired,
                changed: &changed,
            };

            let site = n.significant_span();

            match n.kind() {
                K::Data | K::ResearchSample => {}
                K::Binding | K::Domain | K::Intervention => {
                    let (i, t) = scope.port(n)?;

                    let producer = if n.kind() == K::Binding
                        && let Some(query) = scope.observation(expr(n)?, &sources, &samples, i, &t)?
                    {
                        Producer::Observation { query: query.into(), evidence: None }
                    } else {
                        scope.producer(n, &t)?
                    };

                    if let Some((_, first)) = producers.insert(i, (producer, site)) {
                        return Err(invalid(n).with_related(first));
                    }
                }
                K::Given => filters.push(scope.test(expr(n)?)?),
                K::Contract | K::Guard => {
                    let guard = if n.kind() == K::Guard {
                        guards.push(scope.test(expr(n)?)?);

                        Some(guards.len() - 1)
                    } else {
                        None
                    };

                    for clause in n
                        .parts()
                        .filter(|x| x.kind() == K::Contract)
                        .chain(guard.is_none().then_some(n))
                    {
                        for e in clause.parts().filter(|x| is_expr(*x)) {
                            if let Some(check) = scope.information(e, clause, guard, &sources, &samples)? {
                                information.push(check);
                                continue;
                            }

                            requirements.push(Obligation {
                                guard,
                                predicate: scope.test(e)?,
                                post: marker(clause, Token::Ensures),
                                mandatory: marker(clause, Token::Static),
                            });
                        }
                    }
                }
                K::Target if form == K::Query => {
                    if target.replace(scope.test(expr(n)?)?).is_some() {
                        return Err(invalid(n));
                    }
                }
                K::Expect if form == K::Hypothesis => {
                    if target.replace(scope.test(expr(n)?)?).is_some() {
                        return Err(invalid(n));
                    }
                }
                K::Record if form == K::Experiment => {
                    if marker(n, Token::Every) {
                        return Err(invalid(n));
                    }

                    let k = subject(n)?;

                    if !unique.insert(k.clone()) {
                        return Err(invalid(n));
                    }

                    records.push((k.clone(), scope.read(&k, n)?.0, site))
                }
                K::Candidate if form == K::Query => {
                    let key = subject(n)?;

                    if !unique.insert(key.clone()) {
                        return Err(invalid(n));
                    }

                    let (predicate, revision) = if let Some((origin, p)) = premises.get(key.as_str()) {
                        let local = Scope { module: &origin.module, ..scope };

                        (local.test(expr(*p)?)?, 1)
                    } else {
                        let k = scope.member(&key, n)?;
                        let p = model.premises.get(k).ok_or_else(|| issue(n, E::Unknown))?;

                        let read = match p.test {
                            millrace_expression_ir::OperandIr::Input(i) => Read::Port(i),
                            _ => Read::Output(model.premise_roots[k]),
                        };

                        (
                            Test {
                                left: Term { arm: Arm::Shared, read },
                                right: Term::fixed(V::Boolean(true)),
                                relation: C::Equal,
                                site,
                            },
                            p.revision,
                        )
                    };

                    candidates.push(Candidate { name: key, predicate, revision })
                }
                K::Premise => {}
                K::Find | K::Prove | K::Derive => {
                    let r = match n.kind() {
                        K::Derive if form == K::Query => Request::Derive(scope.port(n)?.0),
                        K::Find if form == K::Query && marker(n, Token::Minimal) => Request::Supports,
                        K::Find if form == K::Hypothesis && marker(n, Token::Counterexample) => Request::Counterexample,
                        K::Prove if form != K::Experiment => Request::Prove,
                        _ => return Err(invalid(n)),
                    };

                    if request.replace(r).is_some() {
                        return Err(invalid(n));
                    }
                }
                K::Explain => {
                    let which = n.parts().nth(1).unwrap().token_kind().unwrap();

                    if !explanations.insert(which as u16) {
                        return Err(invalid(n));
                    }

                    if !match which {
                        Token::Difference => form == K::Experiment && paired,
                        Token::Derivation => form == K::Query,
                        Token::Counterexamples => form != K::Experiment,
                        _ => false,
                    } {
                        return Err(invalid(n));
                    }
                }
                _ => return Err(issue(n, E::Unsupported)),
            }
        }

        if form == K::Experiment && !records.is_empty() {
            request = Some(Request::Record)
        }

        let request = request.ok_or_else(|| invalid(root))?;

        if request != Request::Record && target.is_none() || request != Request::Supports && !candidates.is_empty() {
            return Err(invalid(root));
        }

        if let Request::Derive(i) = request
            && matches!(producers.get(&i), Some((Producer::Fixed(_), _)))
        {
            return Err(invalid(root));
        }

        for (name, v) in &model.defaults {
            let id = model.ports[name].0;

            producers.entry(id).or_insert((Producer::Fixed(*v), model.port_sites[&id]));
        }

        use millrace_model_ir::study::Form;

        Ok(Study {
            origins: millrace_model_ir::study::ObservationOrigins::capture(&producers),
            samples,
            form: match form {
                K::Experiment => Form::Experiment,
                K::Hypothesis => Form::Hypothesis,
                K::Query => Form::Query,
                _ => unreachable!("expanded study"),
            },
            declaration: root.significant_span(),
            site: root.name().unwrap().span(),
            model: self.model,
            instance: self.instance,
            records,
            filters,
            guards,
            requirements,
            information,
            candidates,
            producers,
            request,
            target,
            inclusions: self.inclusions,
            explain: !explanations.is_empty(),
        })
    }
}
