use super::{
    B, Builder, Checked, D, E, Instance, K, LocalScope, LocalSymbol, N, Node, Op, Slot, Symbol, T,
    Token, V, args, expr, is_expr, issue, marker, name, params, type_node,
};
use millrace_symbols::{Axis, Parameters};
use std::sync::Arc;
type Input = (Arc<str>, T, bool);

/// Pairs in written order, pointing to their formal slot.
fn order<'a>(list: Node<'a>, labels: &[(&str, bool)]) -> Checked<Vec<(usize, Node<'a>)>> {
    let mut named = false;
    let mut seen = vec![false; labels.len()];
    let mut out = vec![];
    for (next, arg) in args(list).enumerate() {
        let index = if let Some(key) = arg.name() {
            named = true;
            labels
                .iter()
                .position(|(k, _)| *k == key.text())
                .ok_or_else(|| issue(arg, E::InvalidCall))?
        } else if !named && labels.get(next).is_some_and(|p| p.1) {
            next
        } else {
            return Err(issue(arg, E::InvalidCall));
        };
        if std::mem::replace(&mut seen[index], true) {
            return Err(issue(arg, E::Duplicate));
        }
        out.push((index, expr(arg)?))
    }
    Ok(out)
}

impl<'a> Builder<'_, 'a> {
    pub(super) fn postfix(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let mut parts = n.parts().peekable();
        let head = parts.next().unwrap();
        let hint = want.filter(|_| parts.peek().is_none());
        let mut v = match head.kind() {
            K::Group => self.value(expr(head)?, hint)?,
            K::Sequence => self.sequence(head, hint)?,
            K::Integer | K::Decimal => self.number(head, hint)?,
            _ if matches!(head.token_kind(), Some(Token::True | Token::False)) => self.emit(
                head,
                T::Bool,
                Op::Literal(V::Bool(head.token_kind() == Some(Token::True))),
            ),
            _ if self.scope.contains_key(head.text()) => self.scope[head.text()].slot,
            _ if self.member(head.text()).is_some() => {
                let (entry, t) = self.member(head.text()).unwrap().clone();
                self.emit(head, t, Op::Constant(entry))
            }
            _ => {
                let mut key = head.text().to_owned();
                let mut symbol = self.symbol(head, &key).ok();
                while symbol.as_ref().is_none_or(|s| s.name.is_empty())
                    && parts.peek().is_some_and(|t| t.kind() == K::Member)
                {
                    key.push('.');
                    key.push_str(name(parts.next().unwrap())?);
                    symbol = self.symbol(head, &key).ok()
                }
                let actuals = parts.next_if(|x| x.kind() == K::Specialise);
                let call = parts.next_if(|x| x.kind() == K::Arguments);
                if let Some(s) = symbol {
                    let node = self
                        .world
                        .types
                        .index
                        .node(&s)
                        .ok_or_else(|| issue(head, E::Unknown))?;
                    let types = if let Some(list) = actuals {
                        self.world
                            .types
                            .args(&self.inst.symbol.module, list, &self.inst.env)?
                    } else if let (Some(list), Some(_)) = (call, node.child(K::GenericList)) {
                        self.infer(node, list)?
                    } else {
                        vec![]
                    };
                    match node.kind() {
                        K::Constant | K::Function | K::Predicate => {
                            let id = self.world.instance(s, types, head)?;
                            let inst = self.world.entries[id].clone();
                            let id = self.world.first + id;
                            let T::Callable(_, out) = &inst.signature else {
                                unreachable!()
                            };
                            let (v, callee) = if node.kind() == K::Constant {
                                (self.emit(head, (**out).clone(), Op::Constant(id)), None)
                            } else {
                                (
                                    self.emit(
                                        head,
                                        inst.signature.clone(),
                                        Op::Literal(V::Callable(id)),
                                    ),
                                    Some(inst),
                                )
                            };
                            if let Some(list) = call {
                                self.invoke(v, list, callee)?
                            } else {
                                v
                            }
                        }
                        K::Nominal | K::Alias | K::Event | K::Quantity => {
                            let list = call.ok_or_else(|| issue(n, E::InvalidCall))?;
                            let ty = self.world.types.instantiate(&s, types.clone(), head)?;
                            if matches!(ty, T::Number(..)) {
                                let slot =
                                    self.arguments(list, &[("value".into(), ty, true)], None)?[0];
                                self.check_quantity(s, types, slot)?;
                                slot
                            } else {
                                self.construct(ty, list)?
                            }
                        }
                        _ => return Err(issue(head, E::Inaccessible)),
                    }
                } else if key == "pi" && actuals.is_none() && call.is_none() {
                    self.emit(
                        head,
                        T::number(D::Real),
                        Op::Literal(V::Num(N::Real(std::f64::consts::PI))),
                    )
                } else if let (None, Some(list)) = (actuals, call) {
                    self.intrinsic(&key, list, want)?
                } else {
                    return Err(issue(head, E::Unknown));
                }
            }
        };
        for suffix in parts {
            v = match suffix.kind() {
                K::Transpose => self.apply(suffix, B::Transpose, &[v])?,
                K::Arguments => self.invoke(v, suffix, None)?,
                K::Index => {
                    let mut operands = vec![v];
                    for i in suffix.parts().filter(|x| is_expr(*x)) {
                        operands.push(self.expect(i, &T::number(D::Int))?)
                    }
                    self.apply(suffix, B::Index, &operands)?
                }
                K::Member => {
                    let ty = self.ty(v).clone();
                    let (_, fields) = self.fields(&ty, suffix)?;
                    let key = name(suffix)?;
                    let (i, (_, ty, _)) = fields
                        .into_iter()
                        .enumerate()
                        .find(|(_, f)| &*f.0 == key)
                        .ok_or_else(|| issue(suffix, E::Unknown))?;
                    self.emit(suffix, ty, Op::Field(v, i))
                }
                _ => return Err(issue(suffix, E::InvalidCall)),
            }
        }
        Ok(v)
    }
    fn infer(&mut self, decl: Node<'a>, args: Node<'a>) -> Checked<Vec<T>> {
        let mut env = Parameters::default();
        let ps: Vec<_> = params(decl).collect();
        let labels = ps
            .iter()
            .map(|&p| Ok((name(p)?, marker(p, Token::Pos))))
            .collect::<Checked<Vec<_>>>()?;
        for (i, e) in order(args, &labels)? {
            if let Some(t) = self.static_type(e) {
                infer_type(type_node(ps[i])?, &t, &mut env)?
            }
        }
        let mut out = vec![];
        for g in decl
            .child(K::GenericList)
            .unwrap()
            .parts()
            .filter(|p| p.kind() == K::Generic)
        {
            if let Some(t) = env.remove(name(g)?) {
                out.push(t)
            } else {
                break;
            }
        }
        Ok(out)
    }
    fn invoke(
        &mut self,
        callee: Slot,
        list: Node<'a>,
        decl: Option<Instance<'a>>,
    ) -> Checked<Slot> {
        let T::Callable(inputs, out) = self.ty(callee).clone() else {
            return Err(issue(list, E::InvalidCall));
        };
        let arguments = self.arguments(list, &inputs, decl)?;
        Ok(self.emit(list, (*out).clone(), Op::Call { callee, arguments }))
    }
    fn arguments(
        &mut self,
        list: Node<'a>,
        inputs: &[Input],
        decl: Option<Instance<'a>>,
    ) -> Checked<Box<[Slot]>> {
        let labels = inputs
            .iter()
            .map(|(key, _, pos)| (&**key, *pos))
            .collect::<Vec<_>>();
        let mut slots = vec![None; inputs.len()];
        for (i, e) in order(list, &labels)? {
            slots[i] = Some(self.expect(e, &inputs[i].1)?)
        }
        if slots.iter().any(Option::is_none) {
            let inst = decl.ok_or_else(|| issue(list, E::InvalidCall))?;
            let source = inst.source;
            let old = std::mem::replace(&mut self.inst, inst);
            let scope = std::mem::take(&mut self.scope);
            for (i, p) in params(source).enumerate() {
                let v = if let Some(v) = slots[i] {
                    v
                } else {
                    let e = expr(p).map_err(|_| issue(list, E::InvalidCall))?;
                    let v = self.default_value(e, &inputs[i].1)?;
                    slots[i] = Some(v);
                    v
                };
                self.bind(p, v, false)?
            }
            self.scope = scope;
            self.inst = old;
        }
        slots
            .into_iter()
            .collect::<Option<_>>()
            .ok_or_else(|| issue(list, E::InvalidCall))
    }
    fn fields(&mut self, t: &T, at: Node<'a>) -> Checked<(Instance<'a>, Vec<Input>)> {
        let T::Nominal(key, types) = t else {
            return Err(issue(at, E::TypeMismatch));
        };
        let (m, k) = key.rsplit_once('.').ok_or_else(|| issue(at, E::Unknown))?;
        let symbol = Symbol::local(m, k);
        let source = self
            .world
            .types
            .index
            .node(&symbol)
            .ok_or_else(|| issue(at, E::Unknown))?;
        if source.kind() == K::Opaque {
            return Err(issue(at, E::Inaccessible));
        }
        let env = self
            .world
            .types
            .parameters(m, source, &mut types.to_vec())?;
        let mut fields = vec![];
        if let Some(inner) = source.child(K::Type) {
            fields.push((
                "value".into(),
                self.world.types.resolve(m, inner, &env)?,
                true,
            ))
        } else {
            for f in source.parts().filter(|n| n.kind() == K::Field) {
                fields.push((
                    name(f)?.into(),
                    self.world.types.resolve(m, type_node(f)?, &env)?,
                    false,
                ))
            }
        }
        Ok((
            Instance {
                symbol,
                env,
                source,
                signature: t.clone(),
            },
            fields,
        ))
    }
    fn construct(&mut self, ty: T, list: Node<'a>) -> Checked<Slot> {
        let (inst, fields) = self.fields(&ty, list)?;
        let slots = self.arguments(list, &fields, None)?;
        let mut scope = LocalScope::default();
        for ((k, _, _), &slot) in fields.iter().zip(slots.iter()) {
            if scope
                .insert(
                    k.to_string(),
                    LocalSymbol {
                        slot,
                        mutable: false,
                    },
                )
                .is_some()
            {
                return Err(issue(inst.source, E::Duplicate));
            }
        }
        let old = std::mem::replace(&mut self.inst, inst);
        let source = self.inst.source;
        if let Some(t) = source.child(K::Type) {
            self.quantity(t, slots[0])?;
        } else {
            for (field, &slot) in source
                .parts()
                .filter(|n| n.kind() == K::Field)
                .zip(slots.iter())
            {
                self.quantity(type_node(field)?, slot)?;
            }
        }
        self.isolated(scope, self.inst.source)?;
        self.inst = old;
        Ok(self.emit(list, ty, Op::Record(slots)))
    }
    fn intrinsic(&mut self, key: &str, list: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let (op, first, second) = match key {
            "max" => (B::Max, "x", "y"),
            "min" => (B::Min, "x", "y"),
            "floor" => (B::Floor, "x", ""),
            "length" => (B::Length, "xs", ""),
            "to_real" => (B::ToReal, "x", ""),
            "cartesian" => (B::Cartesian, "x", "y"),
            "real_part" => (B::RealPart, "z", ""),
            "imag_part" => (B::ImagPart, "z", ""),
            "sqrt" => (B::Sqrt, "x", ""),
            "exp" => (B::Exp, "x", ""),
            "rows" => (B::Rows, "A", ""),
            "cols" => (B::Cols, "A", ""),
            "conj" => (B::Conj, "x", ""),
            "adjoint" => (B::Adjoint, "A", ""),
            "dot" => (B::Dot, "x", "y"),
            "outer" => (B::Outer, "x", "y"),
            "rank" => (B::Rank, "A", ""),
            "inverse" => (B::Inverse, "A", ""),
            "matrix_power" => (B::MatrixPower, "A", "n"),
            _ => return Err(issue(list, E::Unknown)),
        };
        let labels = [(first, true), (second, true)];
        let ordered = order(list, &labels[..op.arity()])?;
        if ordered.len() != op.arity() {
            return Err(issue(list, E::InvalidCall));
        }
        let hint = match op {
            B::Cartesian => Some(T::number(
                if want.and_then(T::domain) == Some(D::Complex)
                    || ordered.iter().any(|(_, e)| {
                        self.static_type(*e).and_then(|t| t.domain()) == Some(D::Real)
                    })
                {
                    D::Real
                } else {
                    D::Rational
                },
            )),
            B::Sqrt | B::Exp => Some(T::number(D::Real)),
            B::Max | B::Min => ordered
                .iter()
                .find_map(|(_, e)| self.static_type(*e))
                .or_else(|| want.cloned()),
            _ => None,
        };
        let mut slots = [0; 2];
        for (i, e) in ordered {
            slots[i] = if op == B::Cartesian {
                self.expect(e, hint.as_ref().unwrap())?
            } else {
                self.value(e, hint.as_ref())?
            }
        }
        self.apply(list, op, &slots[..op.arity()])
    }
}
fn infer_type(node: Node<'_>, actual: &T, env: &mut Parameters) -> Checked<()> {
    let Some(list) = node.child(K::TypeArguments) else {
        if let Some(p) = node.child(K::Path) {
            env.insert(crate::index::path(p), actual.clone());
        }
        return Ok(());
    };
    let components = match actual {
        T::Vector(t, a, _) => vec![(**t).clone(), T::Axis(a.clone())],
        T::Matrix(t, a, b) => vec![(**t).clone(), T::Axis(a.clone()), T::Axis(b.clone())],
        T::Nominal(_, ts) => ts.to_vec(),
        _ => return Ok(()),
    };
    for (p, t) in list
        .parts()
        .filter(|n| {
            matches!(n.kind(), K::Type | K::Integer) || n.token_kind() == Some(Token::Question)
        })
        .zip(components)
    {
        if p.kind() == K::Type && !matches!(t, T::Axis(Axis::Dynamic)) {
            infer_type(p, &t, env)?
        }
    }
    Ok(())
}
