use crate::index::issue;
use crate::{Index, Types};
use millrace_core::{ColumnId, ExpressionId, InputId, RootId};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_expression_ir::{BinaryOperator as Op, ExpressionIr as Ir, OperandIr as Arg};
use millrace_model_ir::InputIr;
use millrace_numerics::Rational;
use millrace_symbols::{
    BindingSource, Domain as D, InputAccess, InputBinding, QuantityType, ScalarValue as Scalar,
    Type as T, Unit, ValueType,
};
use millrace_syntax::{Kind as K, SyntaxNode as Node};
use millrace_type_checker::{assignable, scalar_result};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

pub use millrace_model_ir::{BoundModel, Condition};
#[derive(Clone)]
struct Value(Arg, T);
type Checked<V> = Result<V, Issue>;
pub(crate) type Evaluate = fn(
    &millrace_expression_ir::routine::Routines,
    millrace_source::SourceSpan,
) -> Checked<millrace_expression_ir::routine::Data>;
struct Binder<'a> {
    evaluate: Evaluate,
    types: Types<'a>,
    module: &'a str,
    model: BoundModel,
    defs: Map<&'a str, Node<'a>>,
    values: Map<&'a str, Value>,
    active: Set<&'a str>,
    locals: Map<String, Value>,
    depth: usize,
}
fn repr(t: &T, n: Node<'_>) -> Checked<ValueType> {
    Ok(match t {
        T::Bool => ValueType::Boolean,
        T::Number(D::Int, _) => QuantityType::integer(Unit::Scalar).into(),
        T::Number(D::Rational, _) => QuantityType::rational(Unit::Scalar).into(),
        _ => return Err(issue(n, E::Unsupported)),
    })
}
fn body(n: Node<'_>) -> Checked<Node<'_>> {
    n.parts()
        .find(|c| {
            matches!(
                c.kind(),
                K::Conditional
                    | K::Or
                    | K::And
                    | K::Compare
                    | K::Sum
                    | K::Product
                    | K::Unary
                    | K::Power
                    | K::Postfix
            )
        })
        .ok_or_else(|| issue(n, E::Missing))
}
fn literal(n: Node<'_>) -> bool {
    n.significant()
        .all(|t| matches!(t.kind(), K::Integer | K::Decimal) || matches!(t.text(), "(" | ")" | "-"))
}
pub fn parse_number(text: &str, scale: i64) -> Option<Rational> {
    let raw = text.replace('_', "");
    let (a, b) = raw.split_once('.').unwrap_or((&raw, ""));
    if a.trim_start_matches('-').is_empty()
        || !a
            .strip_prefix('-')
            .unwrap_or(a)
            .bytes()
            .all(|x| x.is_ascii_digit())
        || !b.bytes().all(|x| x.is_ascii_digit())
    {
        return None;
    }
    let mut digits = format!("{a}{b}");
    let mut power = scale.checked_sub(b.len() as i64)?;
    while digits.ends_with('0') {
        digits.pop();
        power = power.checked_add(1)?;
    }
    if matches!(digits.as_str(), "" | "-") {
        return Some(0.into());
    }
    let n = digits.parse::<i64>().ok()?;
    let k = 10i64.checked_pow(u32::try_from(power.unsigned_abs()).ok()?)?;
    if power >= 0 {
        Some(n.checked_mul(k)?.into())
    } else {
        Rational::new(n, k).ok()
    }
}
pub fn bind_model<'a>(
    index: &'a Index,
    module: &'a str,
    name: &str,
    evaluate: Evaluate,
) -> Checked<BoundModel> {
    let id = index.resolve(module, name).ok_or_else(|| {
        Issue::new(
            index
                .tree(module)
                .expect("known module")
                .roots()
                .next()
                .unwrap()
                .span(),
            E::Unknown,
            name,
        )
    })?;
    let n = index.node(&id).unwrap();
    let module = index.modules.get_key_value(&*id.module).unwrap().0.as_str();
    if n.kind() != K::Model {
        return Err(issue(n, E::TypeMismatch));
    }
    let mut b = Binder {
        evaluate,
        types: Types::new(index),
        module,
        model: BoundModel::default(),
        defs: Map::new(),
        values: Map::new(),
        active: Set::new(),
        locals: Map::new(),
        depth: 0,
    };
    let mut outputs = vec![];
    let mut members: Vec<_> = n
        .parts()
        .filter_map(|d| d.name().map(|name| (name.text(), d)))
        .collect();
    members.sort_unstable_by_key(|(name, d)| (*name, d.kind() as u8));
    for &(_, d) in &members {
        let Some(key) = d.name().map(|n| n.text()) else {
            continue;
        };
        match d.kind() {
            K::Input | K::ParameterPort | K::Observation => {
                let ty = b.annotation(d)?;
                if d.child(K::Path).is_some() {
                    return Err(issue(d, E::Inaccessible));
                }
                let slot = InputId(b.model.ir.inputs.len() as u64);
                let binding = InputBinding::column(ColumnId(slot.0), repr(&ty, d)?);
                b.model.ir.inputs.insert(slot, InputIr::Direct(binding));
                b.model.port_sites.insert(slot, d.name().unwrap().span());
                b.model.ports.insert(key.into(), (slot, ty.clone()));
                b.values.insert(key, Value(Arg::Input(slot), ty.clone()));
                if let Ok(e) = body(d) {
                    let v = b.expr(e, Some(&ty))?;
                    if let Arg::Input(i) = v.0
                        && let InputIr::Direct(InputBinding {
                            source: BindingSource::Fixed(value),
                            ..
                        }) = b.model.ir.inputs[&i]
                    {
                        b.model.defaults.insert(key.into(), value);
                    } else {
                        return Err(issue(e, E::Unsupported));
                    }
                }
            }
            K::Definition | K::Constant | K::Premise => {
                b.defs.insert(key, d);
            }
            K::Output => {
                outputs.push((key, d));
                if body(d).is_ok() {
                    b.defs.insert(key, d);
                }
            }
            K::Instance | K::Driver | K::State => return Err(issue(d, E::Unsupported)),
            _ => {}
        }
    }
    for &(_, d) in &members {
        if !matches!(
            d.kind(),
            K::Definition | K::Constant | K::Premise | K::ParameterPort | K::Observation | K::Input
        ) {
            continue;
        }
        let key = d.name().unwrap().text();
        let value = b.named(key, d)?;
        if d.kind() == K::Premise {
            b.premise(d, key, value.clone())?;
        }
        if let Some((port, _)) = b.model.ports.get(key) {
            b.invariant(d, value, Some(*port), None)?;
        }
    }
    for &(key, d) in &outputs {
        if body(d).is_err() && b.defs.get(key).is_none_or(|v| v.kind() != K::Definition) {
            return Err(issue(d, E::Missing));
        }
        let ty = b.annotation(d)?;
        let v = b.named(key, d)?;
        if !assignable(&ty, &v.1) {
            return Err(issue(d, E::TypeMismatch));
        }
        let v = b.widen(v, &ty, d)?;
        let root = b.publish(v.clone(), d)?;
        b.invariant(d, v, None, Some(root))?;
        b.model.outputs.insert(key.to_owned(), (root, ty));
    }
    let owner: std::sync::Arc<str> = id.qualified().into();
    for (&name, value) in &b.values {
        b.model.definitions.insert(
            millrace_symbols::Symbol::local(owner.clone(), name),
            value.0,
        );
    }
    b.contracts(n, None)?;
    for (key, d) in outputs {
        let root = b.model.outputs[key].0;
        b.locals.insert("result".into(), b.values[key].clone());
        b.contracts(d, Some(root))?;
        b.locals.remove("result");
    }
    Ok(b.model)
}
impl<'a> Binder<'a> {
    fn annotation(&mut self, n: Node<'a>) -> Checked<T> {
        self.types.resolve(
            self.module,
            n.child(K::Type).ok_or_else(|| issue(n, E::Missing))?,
            &Map::new(),
        )
    }
    fn emit(&mut self, n: Node<'_>, expr: Ir, ty: T) -> Value {
        let id = ExpressionId(self.model.ir.expressions.len() as u64);
        self.model.origins.insert(id, n.significant_span());
        self.model.ir.expressions.insert(id, expr);
        Value(Arg::Expression(id), ty)
    }
    fn fixed(&mut self, n: Node<'_>, value: Scalar, ty: T) -> Checked<Value> {
        let id = InputId(self.model.ir.inputs.len() as u64);
        let input = InputBinding {
            ty: repr(&ty, n)?,
            source: BindingSource::Fixed(value),
            access: InputAccess::Readable,
        };
        self.model.ir.inputs.insert(id, InputIr::Direct(input));
        Ok(Value(Arg::Input(id), ty))
    }
    fn boolean(&mut self, n: Node<'_>, v: bool) -> Value {
        self.fixed(n, Scalar::Boolean(v), T::Bool).expect("bool")
    }
    fn publish(&mut self, v: Value, n: Node<'_>) -> Checked<RootId> {
        let step = match v.0 {
            Arg::Expression(i) => i,
            Arg::Input(_) => {
                let yes = self.boolean(n, true);
                let copy = self.branch(n, yes, v.clone(), v)?;
                let Arg::Expression(i) = copy.0 else {
                    unreachable!()
                };
                i
            }
        };
        let id = RootId(self.model.ir.roots.len() as u64);
        self.model.ir.roots.insert(id, step);
        Ok(id)
    }
    fn widen(&mut self, v: Value, t: &T, n: Node<'_>) -> Checked<Value> {
        if &v.1 == t {
            return Ok(v);
        }
        if !assignable(t, &v.1) {
            return Err(issue(n, E::TypeMismatch));
        }
        let one = self.emit(n, Ir::One, T::number(D::Rational));
        Ok(self.emit(n, Ir::binary(Op::Multiply, v.0, one.0), t.clone()))
    }
    fn named(&mut self, key: &'a str, at: Node<'a>) -> Checked<Value> {
        if let Some(v) = self.locals.get(key).or_else(|| self.values.get(key)) {
            return Ok(v.clone());
        }
        let d = if let Some(&v) = self.defs.get(key) {
            v
        } else if let Some(n) = self
            .types
            .index
            .resolve(self.module, key)
            .and_then(|id| self.types.index.node(&id))
            .filter(|n| n.kind() == K::Constant)
        {
            n
        } else {
            return Err(issue(at, E::Unknown));
        };
        if !self.active.insert(key) {
            return Err(issue(at, E::Cycle).with_related(d.span()));
        }
        let ty = if d.child(K::Type).is_some() {
            Some(self.annotation(d)?)
        } else {
            None
        };
        let mut v = self.expr(body(d)?, ty.as_ref())?;
        if let Some(t) = ty {
            v = self.widen(v, &t, d)?
        }
        if d.kind() == K::Premise && v.1 != T::Bool {
            return Err(issue(d, E::TypeMismatch));
        }
        self.active.remove(key);
        self.values.insert(key, v.clone());
        Ok(v)
    }
    fn branch(&mut self, n: Node<'_>, g: Value, a: Value, b: Value) -> Checked<Value> {
        if g.1 != T::Bool {
            return Err(issue(n, E::TypeMismatch));
        }
        let ty = if assignable(&a.1, &b.1) {
            a.1.clone()
        } else {
            b.1.clone()
        };
        let a = self.widen(a, &ty, n)?;
        let b = self.widen(b, &ty, n)?;
        Ok(self.emit(
            n,
            Ir::If {
                guard: g.0,
                when_true: a.0,
                when_false: b.0,
            },
            ty,
        ))
    }
    fn negate(&mut self, n: Node<'_>, v: Value) -> Checked<Value> {
        let yes = self.boolean(n, true);
        let no = self.boolean(n, false);
        self.branch(n, v, no, yes)
    }
    fn binary(&mut self, n: Node<'_>, op: &str, a: Value, b: Value) -> Checked<Value> {
        let t = scalar_result(op, &a.1, &b.1).ok_or_else(|| issue(n, E::TypeMismatch))?;
        if !matches!(op, "*" | "/") && a.1 != b.1 {
            return Err(issue(n, E::TypeMismatch));
        }
        let binary = match op {
            "+" => Op::Add,
            "-" => Op::Subtract,
            "*" => Op::Multiply,
            "/" => Op::Divide,
            "max" => Op::Max,
            ">" => Op::Greater,
            "<" => return Ok(self.emit(n, Ir::binary(Op::Greater, b.0, a.0), t)),
            ">=" | "<=" => {
                let v = self.binary(n, if op == ">=" { "<" } else { ">" }, a, b)?;
                return self.negate(n, v);
            }
            "&&" | "||" => {
                let other = self.boolean(n, op == "||");
                return if op == "&&" {
                    self.branch(n, a, b, other)
                } else {
                    self.branch(n, a, other, b)
                };
            }
            "==" | "!=" => {
                let eq = if a.1 == T::Bool {
                    let no = self.negate(n, b.clone())?;
                    self.branch(n, a, b, no)?
                } else {
                    let le = self.binary(n, "<=", a.clone(), b.clone())?;
                    let ge = self.binary(n, ">=", a, b)?;
                    self.binary(n, "&&", le, ge)?
                };
                return if op == "==" {
                    Ok(eq)
                } else {
                    self.negate(n, eq)
                };
            }
            "min" => {
                let g = self.binary(n, "<", a.clone(), b.clone())?;
                return self.branch(n, g, a, b);
            }
            _ => return Err(issue(n, E::Unsupported)),
        };
        Ok(self.emit(n, Ir::binary(binary, a.0, b.0), t))
    }
    fn pair(&mut self, a: Node<'a>, b: Node<'a>, want: Option<&T>) -> Checked<(Value, Value)> {
        if literal(a) && !literal(b) {
            let rhs = self.expr(b, want)?;
            let lhs = self.expr(a, Some(&rhs.1))?;
            Ok((lhs, rhs))
        } else {
            let lhs = self.expr(a, want)?;
            let rhs = self.expr(b, Some(&lhs.1))?;
            Ok((lhs, rhs))
        }
    }
    fn expr(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Value> {
        if self.depth >= 96 {
            return Err(issue(n, E::ResourceLimit));
        }
        self.depth += 1;
        let r = self.inner(n, want);
        self.depth -= 1;
        if let Ok(v) = &r {
            self.model.uses.insert(n.span(), v.0);
        }
        r
    }
    fn inner(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Value> {
        let mut parts = n.parts();
        let first = parts.next().ok_or_else(|| issue(n, E::Missing))?;
        match n.kind() {
            K::Conditional => {
                let mut xs = n.parts().filter(|x| !x.kind().token());
                let g = self.expr(xs.next().unwrap(), Some(&T::Bool))?;
                let (a, b) = self.pair(xs.next().unwrap(), xs.next().unwrap(), want)?;
                self.branch(n, g, a, b)
            }
            K::Unary => {
                let x = self.expr(parts.next().unwrap(), want)?;
                if first.text() == "!" {
                    self.negate(n, x)
                } else {
                    let zero = self.fixed(n, Scalar::Integer(0), x.1.clone())?;
                    self.binary(n, "-", zero, x)
                }
            }
            K::Postfix => {
                if let Some(call) = parts.next() {
                    if call.kind() != K::Arguments || parts.next().is_some() {
                        return Err(issue(n, E::Unsupported));
                    }
                    let args = call
                        .parts()
                        .filter(|x| x.kind() == K::Argument)
                        .map(body)
                        .collect::<Checked<Vec<_>>>()?;
                    match (first.text(), args.as_slice()) {
                        ("max" | "min", [a, b]) => {
                            let (a, b) = self.pair(*a, *b, want)?;
                            self.binary(n, first.text(), a, b)
                        }
                        ("floor", [x]) => {
                            let v = self.expr(*x, None)?;
                            let T::Number(_, u) = v.1 else {
                                return Err(issue(n, E::TypeMismatch));
                            };
                            Ok(self.emit(n, Ir::Floor(v.0), T::Number(D::Int, u)))
                        }
                        (key, _) => {
                            let function = self
                                .types
                                .index
                                .resolve(self.module, key)
                                .and_then(|s| self.types.index.node(&s))
                                .ok_or_else(|| issue(first, E::Unknown))?;
                            if function.kind() == K::Function {
                                use millrace_expression_ir::routine::Data;
                                use millrace_numerics::Number;
                                let ir =
                                    crate::routine::closed(self.types.index, self.module, n, want)?;
                                let scalar = match (self.evaluate)(&ir, n.significant_span())? {
                                    Data::Num(Number::Int(i)) => Scalar::Integer(i),
                                    Data::Num(Number::Ratio(q)) => Scalar::Ratio {
                                        numerator: q.numerator(),
                                        denominator: q.denominator(),
                                    },
                                    Data::Bool(v) => Scalar::Boolean(v),
                                    _ => return Err(issue(n, E::Unsupported)),
                                };
                                return self.fixed(n, scalar, ir.entries[0].result.clone());
                            }
                            if function.kind() != K::Predicate {
                                return Err(issue(n, E::Unsupported));
                            }
                            let params: Vec<_> = function
                                .child(K::Parameters)
                                .unwrap()
                                .parts()
                                .filter(|p| p.kind() == K::Parameter)
                                .collect();
                            if args.len() != params.len() {
                                return Err(issue(call, E::InvalidCall));
                            }
                            let mut scope = Map::new();
                            for (p, a) in params.into_iter().zip(args) {
                                let ty = self.annotation(p)?;
                                let val = self.expr(a, Some(&ty))?;
                                scope.insert(
                                    p.name().unwrap().text().to_string(),
                                    self.widen(val, &ty, a)?,
                                );
                            }
                            let old = std::mem::replace(&mut self.locals, scope);
                            let result = self.expr(body(function)?, Some(&T::Bool));
                            self.locals = old;
                            result
                        }
                    }
                } else if first.kind() == K::Group {
                    self.expr(body(first)?, want)
                } else if matches!(first.kind(), K::Integer | K::Decimal) {
                    let ty = want
                        .filter(|t| matches!(t, T::Number(_, _)))
                        .cloned()
                        .unwrap_or_else(|| {
                            T::number(if first.kind() == K::Integer {
                                D::Int
                            } else {
                                D::Rational
                            })
                        });
                    let T::Number(d, u) = &ty else { unreachable!() };
                    let v =
                        parse_number(first.text(), u.scale().ok_or_else(|| issue(n, E::Domain))?)
                            .ok_or_else(|| issue(n, E::Domain))?;
                    let s = if v.denominator() == 1 {
                        Scalar::Integer(v.numerator())
                    } else if *d == D::Rational {
                        Scalar::Ratio {
                            numerator: v.numerator(),
                            denominator: v.denominator(),
                        }
                    } else {
                        return Err(issue(n, E::Domain));
                    };
                    self.fixed(n, s, ty)
                } else if matches!(first.text(), "true" | "false") {
                    Ok(self.boolean(n, first.text() == "true"))
                } else {
                    self.named(first.text(), first)
                }
            }
            K::Product | K::Sum | K::Compare | K::And | K::Or | K::Power => {
                let op = parts.next().unwrap();
                let next = parts.next().unwrap();
                let (a, b) = if matches!(n.kind(), K::Sum | K::Compare) {
                    self.pair(first, next, want)?
                } else {
                    (self.expr(first, None)?, self.expr(next, None)?)
                };
                let mut out = self.binary(op, op.text(), a, b).map_err(|mut e| {
                    e.span = first.significant_span();
                    e.with_related(next.significant_span())
                })?;
                while let Some(op) = parts.next() {
                    let rhs = self.expr(
                        parts.next().unwrap(),
                        if n.kind() == K::Sum {
                            Some(&out.1)
                        } else {
                            None
                        },
                    )?;
                    out = self.binary(op, op.text(), out, rhs)?
                }
                Ok(out)
            }
            _ => Err(issue(n, E::Unsupported)),
        }
    }
    fn premise(&mut self, n: Node<'a>, key: &str, v: Value) -> Checked<()> {
        use millrace_model_ir::Premise;
        let mut p = Premise {
            test: v.0,
            definition: n.span(),
            revision: 1,
            category: "general".into(),
            origin: None,
            rationale: None,
        };
        let mut seen = Set::new();
        for item in n.parts() {
            if item.text() == "premise" {
                break;
            }
            if item.kind() != K::Metadata {
                p.category = item.text().into();
                continue;
            }
            let tag = item.name().unwrap();
            if !seen.insert(tag.text()) {
                return Err(issue(tag, E::Duplicate));
            }
            match tag.text() {
                "revision" => {
                    p.revision = item
                        .child(K::Integer)
                        .and_then(|n| n.text().replace('_', "").parse::<u32>().ok())
                        .filter(|&v| v > 0)
                        .ok_or_else(|| issue(item, E::Domain))?
                }
                "origin" | "rationale" => {
                    let s = item
                        .child(K::String)
                        .filter(|s| s.text().len() > 2)
                        .ok_or_else(|| issue(item, E::Domain))?;
                    let raw = &s.text()[1..s.text().len() - 1];
                    if tag.text() == "origin" {
                        p.origin = Some(raw.into())
                    } else {
                        p.rationale = Some(raw.into())
                    }
                }
                _ => return Err(issue(tag, E::Unknown)),
            }
        }
        let root = self.publish(v, n)?;
        self.model.premise_roots.insert(key.into(), root);
        self.model.premises.insert(key.into(), p);
        Ok(())
    }
    fn invariant(
        &mut self,
        n: Node<'a>,
        v: Value,
        port: Option<InputId>,
        output: Option<RootId>,
    ) -> Checked<()> {
        if let Some(p) = n.child(K::Type).and_then(|t| t.child(K::Path))
            && let Some(sym) = self
                .types
                .index
                .resolve(self.module, &crate::index::path(p))
            && let Some(q) = self.types.index.node(&sym)
            && q.kind() == K::Quantity
        {
            let before = self.model.contracts.len();
            self.locals.insert("value".into(), v);
            self.contracts(q, output)?;
            self.locals.remove("value");
            for c in &mut self.model.contracts[before..] {
                c.port = port;
                c.post = output.is_some();
                c.span = n.significant_span();
            }
        }
        Ok(())
    }
    fn contracts(&mut self, n: Node<'a>, output: Option<RootId>) -> Checked<()> {
        for c in n
            .parts()
            .filter(|n| matches!(n.kind(), K::Contract | K::Guard))
        {
            let guard = if c.kind() == K::Guard {
                Some(self.expr(body(c)?, Some(&T::Bool))?)
            } else {
                None
            };
            for clause in c
                .parts()
                .filter(|n| n.kind() == K::Contract)
                .chain((c.kind() == K::Contract).then_some(c))
            {
                let post = clause.parts().any(|t| t.text() == "ensures");
                let fixed = clause.parts().any(|t| t.text() == "static");
                for e in clause.parts().filter(|n| !n.kind().token()) {
                    if !post && e.significant().any(|t| t.text() == "result") {
                        return Err(issue(e, E::Inaccessible));
                    }
                    let mut v = self.expr(e, Some(&T::Bool))?;
                    if v.1 != T::Bool {
                        return Err(issue(e, E::TypeMismatch));
                    }
                    if let Some(g) = guard.clone() {
                        let yes = self.boolean(e, true);
                        v = self.branch(e, g, v, yes)?;
                    }
                    let test = self.publish(v, e)?;
                    self.model.contracts.push(Condition {
                        port: None,
                        output,
                        test,
                        post,
                        fixed,
                        span: e.significant_span(),
                    })
                }
            }
        }
        Ok(())
    }
}
