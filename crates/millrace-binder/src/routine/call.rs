use super::{
    B, Builder, Checked, D, E, Instance, K, LocalScope, LocalSymbol, N, Node, Op, Slot, Symbol, T, Token, V, args,
    expr, is_expr, issue, name, params, type_node,
};

use std::sync::Arc;

pub(super) type Input = (Arc<str>, T, bool);

/// Pairs in written order, pointing to their formal slot.
pub(super) fn order<'a>(list: Node<'a>, labels: &[(&str, bool)]) -> Checked<Vec<(usize, Node<'a>)>> {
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
    // A lambda has a stable occurrence in its module and shares only the
    // enclosing type substitution. finish_world gives it a fresh value scope.
    pub(super) fn lambda(&mut self, head: Node<'a>) -> Checked<usize> {
        let symbol = Symbol::local(self.inst.symbol.module.clone(), format!("<lambda@{}>", head.range().start));
        let env = self.inst.env.clone();
        let actuals = env.values().cloned().collect();

        self.world.intern_instance(head, symbol, actuals, env, head)
    }

    pub(super) fn postfix(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let mut parts = n.parts().peekable();
        let head = parts.next().unwrap();
        let hint = want.filter(|_| parts.peek().is_none());

        let payload_hint = hint.map(|ty| match ty {
            T::Nullable(inner) => inner.as_ref(),
            t => t,
        });

        if let Some(ty) = payload_hint
            && let Some(literal) = self.civil_literal(n, head, ty)?
        {
            return Ok(literal);
        }

        let mut v = match head.kind() {
            K::String => return Err(issue(head, E::TypeMismatch)),
            _ if head.token_kind() == Some(Token::NoneLiteral) => {
                let Some(t @ T::Nullable(_)) = hint else {
                    return Err(issue(head, E::TypeMismatch));
                };

                self.emit(head, t.clone(), Op::Literal(V::Absent))
            }
            K::Lambda => {
                let i = self.lambda(head)?;
                let id = self.world.first + i;
                let signature = self.world.entries[i].signature.clone();

                self.emit(head, signature, Op::Literal(V::Callable(id)))
            }
            K::Match => self.match_value(head, hint)?,
            K::BlockExpression => self.block_value(head, hint)?,
            K::Group => self.value(expr(head)?, hint)?,
            K::Sequence => self.sequence(head, payload_hint)?,
            K::DurationLiteral => {
                use millrace_numerics::Rational;

                let mut parts = head.parts();
                let amount = parts.next().ok_or_else(|| issue(head, E::Missing))?;

                let nanos = parts
                    .next()
                    .and_then(|u| u.token_kind())
                    .and_then(Token::nanos_per_unit)
                    .ok_or_else(|| issue(head, E::Domain))?;

                let seconds = Rational::new(nanos as i64, 1_000_000_000).map_err(|_| issue(head, E::Domain))?;

                let value = Rational::from_decimal(amount.text(), 0)
                    .and_then(|v| v.checked_mul(seconds).ok())
                    .ok_or_else(|| issue(amount, E::Domain))?;

                self.emit(head, T::duration(), Op::Literal(V::Num(N::Ratio(value))))
            }
            K::Integer | K::Decimal => self.number(head, payload_hint)?,
            _ if matches!(head.token_kind(), Some(Token::True | Token::False)) => {
                self.emit(head, T::Bool, Op::Literal(V::Bool(head.token_kind() == Some(Token::True))))
            }
            _ if self.scope.contains_key(head.text()) => {
                let local = &self.scope[head.text()];
                let slot = local.slot;

                // A later operand can contain a block that writes this local.
                if local.mutable && self.snapshot_reads {
                    self.emit(head, self.ty(slot).clone(), Op::Copy(slot))
                } else {
                    slot
                }
            }
            _ if self
                .f
                .parameters
                .first()
                .is_some_and(|(key, ty, _)| matches!(ty, T::View(_)) && key.starts_with(head.text()))
                && parts.peek().is_some_and(|p| p.kind() == K::Member)
                && self
                    .scope
                    .contains_key(&format!("{}.{}", head.text(), name(*parts.peek().unwrap())?)) =>
            {
                let field = name(parts.next().unwrap())?;

                self.scope[format!("{}.{}", head.text(), field).as_str()].slot
            }
            _ if head.text() == "per_second"
                && self.member(head.text()).is_none()
                && self.symbol(head, "per_second").is_err() =>
            {
                let list = parts
                    .next()
                    .filter(|x| x.kind() == K::Arguments)
                    .ok_or_else(|| issue(head, E::InvalidCall))?;

                let mut values = args(list);

                let arg = values
                    .next()
                    .filter(|a| a.name().is_none())
                    .ok_or_else(|| issue(list, E::InvalidCall))?;

                if values.next().is_some() {
                    return Err(issue(list, E::InvalidCall));
                }

                let value = self.expect(expr(arg)?, &T::number(D::Real))?;

                self.emit(head, T::rate(), Op::PerSecond(value))
            }
            _ if parts.peek().is_some_and(|p| p.kind() == K::Arguments) && self.projection_scope(head.text()) => {
                self.project(head, parts.next().unwrap())?
            }
            _ if self.member(head.text()).is_some() => {
                let (entry, t) = self.member(head.text()).unwrap().clone();

                self.emit(head, t, Op::Constant(entry))
            }
            _ if parts.peek().is_some_and(|p| p.kind() == K::Member)
                && self
                    .member(&format!("{}.{}", head.text(), name(*parts.peek().unwrap())?))
                    .is_some() =>
            {
                let field = name(parts.next().unwrap())?;

                let (entry, t) = self.member(&format!("{}.{field}", head.text())).unwrap().clone();

                self.emit(head, t, Op::Constant(entry))
            }
            _ => {
                let mut key = head.text().to_owned();

                let owner = if key == "Self" {
                    self.inst.env.get("Self").cloned()
                } else {
                    None
                };

                let mut symbol = if let Some(T::Nominal(id, _)) = &owner {
                    let (module, label) = id.rsplit_once('.').ok_or_else(|| issue(head, E::Unknown))?;

                    Some(Symbol::local(module, label))
                } else {
                    self.symbol(head, &key).ok()
                };

                while symbol.as_ref().is_none_or(|s| s.name.is_empty())
                    && parts.peek().is_some_and(|t| t.kind() == K::Member)
                {
                    key.push('.');
                    key.push_str(name(parts.next().unwrap())?);

                    symbol = self.symbol(head, &key).ok()
                }

                let actuals = parts.next_if(|x| x.kind() == K::Specialise);
                let call = parts.next_if(|x| matches!(x.kind(), K::Arguments | K::Initializer));

                if let Some(list) = call.filter(|c| c.kind() == K::Initializer)
                    && !symbol
                        .as_ref()
                        .and_then(|s| self.world.types.index.node(s))
                        .is_some_and(|node| matches!(node.kind(), K::Nominal | K::Event | K::Alias))
                {
                    return Err(issue(list, E::InvalidCall));
                }

                if let Some(s) = symbol {
                    let node = self.world.types.index.node(&s).ok_or_else(|| issue(head, E::Unknown))?;

                    let types = if let Some(T::Nominal(_, args)) = owner {
                        if actuals.is_some() {
                            return Err(issue(head, E::InvalidCall));
                        }

                        args.to_vec()
                    } else if let Some(list) = actuals {
                        self.world.types.args(&self.inst.symbol.module, list, &self.inst.env)?
                    } else if node.child(K::GenericList).is_some() {
                        let expected = match (parts.peek(), node.kind(), want) {
                            (Some(_), _, _) => None,
                            (_, K::Nominal | K::Event, Some(T::Nullable(inner))) => Some(inner.as_ref()),
                            _ => want,
                        };

                        self.infer(&s, node, call, expected, false)?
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
                                    self.emit(head, inst.signature.clone(), Op::Literal(V::Callable(id))),
                                    Some(inst),
                                )
                            };

                            if let Some(list) = call {
                                self.invoke(v, list, callee)?
                            } else {
                                v
                            }
                        }
                        K::Enum | K::Alias | K::Nominal
                            if call.is_none() && parts.peek().is_some_and(|p| p.kind() == K::Member) =>
                        {
                            let member = parts.next().unwrap();
                            let ty = self.world.types.instantiate(&s, types, head)?;

                            if let T::Enum(e) = &ty {
                                let variant = e
                                    .variants
                                    .get(name(member)?)
                                    .cloned()
                                    .ok_or_else(|| issue(member, E::Unknown))?;

                                self.emit(member, ty, Op::Literal(V::Variant(variant)))
                            } else {
                                self.method_call(&ty, None, member, &mut parts)?
                            }
                        }
                        K::Nominal | K::Alias | K::Event | K::Quantity => {
                            let list = call.ok_or_else(|| issue(n, E::InvalidCall))?;
                            let ty = self.world.types.instantiate(&s, types.clone(), head)?;

                            if matches!(ty, T::Number(..)) {
                                if list.kind() != K::Arguments {
                                    return Err(issue(list, E::InvalidCall));
                                }

                                let slot = self.arguments(list, &[("value".into(), ty, true)], None)?[0];

                                self.check_quantity(s, types, slot)?;

                                slot
                            } else {
                                self.construct(ty, list)?
                            }
                        }
                        _ => return Err(issue(head, E::Inaccessible)),
                    }
                } else if head.token_kind() == Some(Token::Origin) && key == "origin" && call.is_none() {
                    let ty = if let Some(list) = actuals {
                        let mut arguments = self.world.types.args(&self.inst.symbol.module, list, &self.inst.env)?;

                        if arguments.len() != 1 {
                            return Err(issue(head, E::InvalidCall));
                        }

                        arguments.pop().unwrap()
                    } else {
                        want.cloned().ok_or_else(|| issue(head, E::Missing))?
                    };

                    if !matches!(ty, T::Point(_)) {
                        return Err(issue(head, E::TypeMismatch));
                    }

                    self.emit(head, ty, Op::Origin)
                } else if key == "pi" && actuals.is_none() && call.is_none() {
                    self.emit(head, T::number(D::Real), Op::Literal(V::Num(N::Real(std::f64::consts::PI))))
                } else if let (None, Some(list)) = (actuals, call) {
                    self.intrinsic(&key, list, want)?
                } else {
                    return Err(issue(head, E::Unknown));
                }
            }
        };

        while let Some(suffix) = parts.next() {
            v = match suffix.kind() {
                K::Interpret => self.interpret(suffix, v)?,
                K::Member if matches!(self.ty(v), T::Model(..)) => {
                    if super::marker(suffix, Token::Bind) {
                        let list = parts
                            .next_if(|p| p.kind() == K::Arguments)
                            .ok_or_else(|| issue(suffix, E::InvalidCall))?;

                        self.bind_selection(list, v)?
                    } else if super::marker(suffix, Token::Result) {
                        self.demand(suffix, v)?
                    } else {
                        return Err(issue(suffix, E::Unknown));
                    }
                }
                K::Propagate => self.propagate(suffix, v)?,
                K::Member if millrace_symbols::known::collection(self.ty(v)).is_some() => {
                    let list = parts
                        .next()
                        .filter(|n| n.kind() == K::Arguments)
                        .ok_or_else(|| issue(suffix, E::InvalidCall))?;

                    self.collection_method(suffix, list, v)?
                }
                K::Member if matches!(self.ty(v), T::View(_)) => {
                    let list = parts
                        .next()
                        .filter(|n| n.kind() == K::Arguments)
                        .ok_or_else(|| issue(suffix, E::InvalidCall))?;

                    self.view_method(suffix, list, v)?
                }
                K::Member if matches!(self.ty(v), T::Nullable(_)) => {
                    let list = parts.next().ok_or_else(|| issue(suffix, E::InvalidCall))?;

                    self.nullable_member(suffix, list, v)?
                }
                K::Transpose => self.apply(suffix, B::Transpose, &[v])?,
                K::Arguments => self.invoke(v, suffix, None)?,
                K::Index => {
                    let mut operands = vec![v];

                    for i in suffix.parts().filter(|x| is_expr(*x)) {
                        operands.push(self.expect(i, &T::number(D::Int))?)
                    }

                    if let T::Tuple(types) = self.ty(v) {
                        let [_, i] = operands.as_slice() else {
                            return Err(issue(suffix, E::InvalidCall));
                        };

                        let field = self
                            .known
                            .get(i)
                            .and_then(|i| usize::try_from(*i).ok())
                            .ok_or_else(|| issue(suffix, E::Domain))?;

                        let t = types.get(field).ok_or_else(|| issue(suffix, E::Domain))?.clone();

                        self.emit(suffix, t, Op::Field(v, field))
                    } else {
                        self.apply(suffix, B::Index, &operands)?
                    }
                }
                K::Member => {
                    let ty = self.ty(v).clone();

                    use millrace_symbols::known::{self, Operation as O};

                    if known::iteration(&ty).is_some()
                        && let Some(method) =
                            known::method(known::names::ITERATOR, name(suffix)?, &self.inst.symbol.module)
                        && matches!(method.operation, O::Collect | O::Sort)
                    {
                        let list = parts
                            .next()
                            .filter(|n| n.kind() == K::Arguments)
                            .ok_or_else(|| issue(suffix, E::InvalidCall))?;

                        order(list, method.parameters)?;
                        v = self.materialize(list, v, method.operation == O::Sort)?;
                        continue;
                    }

                    if self.lookup_method(&ty, suffix)?.is_some() {
                        v = self.method_call(&ty, Some(v), suffix, &mut parts)?;
                        continue;
                    }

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

    fn invoke(&mut self, callee: Slot, list: Node<'a>, decl: Option<Instance<'a>>) -> Checked<Slot> {
        let T::Callable(inputs, out) = self.ty(callee).clone() else {
            return Err(issue(list, E::InvalidCall));
        };

        let arguments = self.arguments(list, &inputs, decl)?;

        Ok(self.emit(list, (*out).clone(), Op::Call { callee, arguments }))
    }

    fn arguments(&mut self, list: Node<'a>, inputs: &[Input], decl: Option<Instance<'a>>) -> Checked<Box<[Slot]>> {
        self.bind_arguments(list, inputs, decl, None)
    }

    pub(super) fn bind_arguments(
        &mut self,
        list: Node<'a>,
        inputs: &[Input],
        decl: Option<Instance<'a>>,
        receiver: Option<Slot>,
    ) -> Checked<Box<[Slot]>> {
        let visible = inputs.len() - usize::from(receiver.is_some());
        let mut slots = self.explicit_arguments(list, &inputs[..visible], |_| true)?;

        slots.extend(receiver.map(Some));

        self.complete_arguments(list, inputs, decl, slots, receiver, |_, _, _| Ok(None))
    }

    /// Match only the parameters visible at the call site. Preserve written
    /// order for evaluation and formal order for the resulting slots.
    pub(super) fn explicit_arguments(
        &mut self,
        list: Node<'a>,
        inputs: &[Input],
        visible: impl Fn(usize) -> bool,
    ) -> Checked<Vec<Option<Slot>>> {
        let mut slots = vec![None; inputs.len()];

        let labels = inputs
            .iter()
            .enumerate()
            .filter(|(i, _)| visible(*i))
            .map(|(_, (key, _, pos))| (&**key, *pos))
            .collect::<Vec<_>>();

        let positions =
            (labels.len() != inputs.len()).then(|| (0..inputs.len()).filter(|&i| visible(i)).collect::<Vec<_>>());

        for (j, e) in order(list, &labels)? {
            let i = positions.as_ref().map_or(j, |v| v[j]);

            slots[i] = Some(self.expect(e, &inputs[i].1)?);
        }

        Ok(slots)
    }

    pub(super) fn complete_arguments(
        &mut self,
        list: Node<'a>,
        inputs: &[Input],
        decl: Option<Instance<'a>>,
        mut slots: Vec<Option<Slot>>,
        receiver: Option<Slot>,
        mut generate: impl FnMut(&mut Self, usize, &[Option<Slot>]) -> Checked<Option<Slot>>,
    ) -> Checked<Box<[Slot]>> {
        if slots.iter().any(Option::is_none) {
            let inst = decl.ok_or_else(|| issue(list, E::InvalidCall))?;
            let source = inst.source;
            let old = std::mem::replace(&mut self.inst, inst);
            let scope = std::mem::take(&mut self.scope);

            self.receiver(source, receiver)?;

            for (i, p) in params(source).enumerate() {
                let v = if let Some(v) = slots[i] {
                    v
                } else if let Some(v) = generate(self, i, &slots)? {
                    v
                } else {
                    let e = expr(p).map_err(|_| issue(list, E::InvalidCall))?;

                    self.default_value(e, &inputs[i].1)?
                };

                slots[i] = Some(v);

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

    pub(super) fn fields(&mut self, t: &T, at: Node<'a>) -> Checked<(Instance<'a>, Vec<Input>)> {
        let T::Nominal(key, types) = t else {
            return Err(issue(at, E::TypeMismatch));
        };

        let (m, k) = key.rsplit_once('.').ok_or_else(|| issue(at, E::Unknown))?;

        let symbol = Symbol::local(m, k);
        let source = self.world.types.index.node(&symbol).ok_or_else(|| issue(at, E::Unknown))?;

        if source.kind() == K::Opaque {
            return Err(issue(at, E::Inaccessible));
        }

        let env = self.world.types.parameters(m, source, &mut types.to_vec())?;
        let mut fields = vec![];

        if let Some(inner) = source.child(K::Type) {
            fields.push(("value".into(), self.world.types.resolve(m, inner, &env)?, true))
        } else {
            for f in source.parts().filter(|n| n.kind() == K::Field) {
                fields.push((name(f)?.into(), self.world.types.resolve(m, type_node(f)?, &env)?, false))
            }
        }

        Ok((Instance { symbol, env, source, signature: t.clone() }, fields))
    }

    fn construct(&mut self, ty: T, list: Node<'a>) -> Checked<Slot> {
        let (inst, fields) = self.fields(&ty, list)?;

        if (inst.source.child(K::Type).is_none()) != (list.kind() == K::Initializer) {
            return Err(issue(list, E::InvalidCall));
        }

        let slots = self.arguments(list, &fields, None)?;

        self.check_fields(inst, &fields, &slots)?;

        Ok(self.emit(list, ty, Op::Record(slots)))
    }

    pub(super) fn check_fields(&mut self, inst: Instance<'a>, fields: &[Input], slots: &[Slot]) -> Checked<()> {
        let mut scope = LocalScope::default();

        for ((k, _, _), &slot) in fields.iter().zip(slots.iter()) {
            if scope.insert(k.to_string(), LocalSymbol { slot, mutable: false }).is_some() {
                return Err(issue(inst.source, E::Duplicate));
            }
        }

        let old = std::mem::replace(&mut self.inst, inst);
        let source = self.inst.source;

        if let Some(t) = source.child(K::Type) {
            self.quantity(t, slots[0])?;
        } else {
            for (field, &slot) in source.parts().filter(|n| n.kind() == K::Field).zip(slots.iter()) {
                self.quantity(type_node(field)?, slot)?;
            }
        }

        self.isolated(scope, self.inst.source)?;
        self.inst = old;

        Ok(())
    }

    fn grid(&mut self, mode: millrace_numerics::Rounding, list: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let labels = [("x", true), ("step", true), ("anchor", true)];
        let arity = args(list).count();

        if !(2..=3).contains(&arity) {
            return Err(issue(list, E::InvalidCall));
        }

        let ordered = order(list, &labels[..arity])?;

        let evidence =
            |b: &mut Self, index| ordered.iter().find(|(i, _)| *i == index).and_then(|(_, e)| b.static_type(*e));

        let value = evidence(self, 0);
        let point = value.as_ref().or(want).filter(|t| matches!(t, T::Point(_)));

        let grid = evidence(self, 1).or_else(|| match point {
            Some(T::Point(p)) => Some(p.displacement.clone()),
            _ => want.or(value.as_ref()).cloned(),
        });

        let mut slots = [0; 3];

        for (i, e) in ordered {
            let hint = match i {
                0 => point.or_else(|| grid.as_ref().filter(|ty| matches!(ty, T::Number(_, u) if !u.0.is_empty()))),
                1 => grid.as_ref(),
                _ => point.or(grid.as_ref()),
            };

            slots[i] = self.value(e, hint)?;

            if i == 1
                && let Some(super::Statement {
                    action: super::Action::Set(dst, Op::Literal(V::Num(n))),
                    ..
                }) = self.f.body.last()
                && *dst == slots[i]
                && n.compare(N::small(n.domain(), 0)).is_ok_and(|ord| !ord.is_gt())
            {
                return Err(issue(e, E::Domain));
            }
        }

        self.apply(list, B::Grid(mode), &slots[..arity])
    }

    fn intrinsic(&mut self, key: &str, list: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        use millrace_numerics::Rounding;

        let (op, first, second) = match key {
            "max" => (B::Max, "x", "y"),
            "min" => (B::Min, "x", "y"),
            "floor" if args(list).count() > 1 => return self.grid(Rounding::Down, list, want),
            "ceil" => return self.grid(Rounding::Up, list, want),
            "round" => return self.grid(Rounding::NearestEven, list, want),
            "floor" => (B::Floor, "x", ""),
            "length" => (B::Length, "xs", ""),
            "to_real" => (B::ToReal, "x", ""),
            "cartesian" => (B::Cartesian, "x", "y"),
            "real_part" => (B::RealPart, "z", ""),
            "imag_part" => (B::ImagPart, "z", ""),
            "sqrt" => (B::Sqrt, "x", ""),
            "ln" => (B::Ln, "x", ""),
            "erfc" => (B::Erfc, "x", ""),
            "cos" => (B::Cos, "x", ""),
            "sin" => (B::Sin, "x", ""),
            "radix_two_fft" => (B::Fourier, "values", ""),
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
            B::Cartesian => {
                let mut domain = D::Rational;
                let mut units = None;

                if let Some(T::Number(d @ (D::Complex | D::ExactComplex), u)) = want {
                    if *d == D::Complex {
                        domain = D::Real;
                    }

                    units = Some(u.clone());
                }

                for &(_, e) in &ordered {
                    if let Some(T::Number(d, u)) = self.static_type(e) {
                        if d == D::Real {
                            domain = D::Real;
                        }

                        units.get_or_insert(u);
                    }
                }

                Some(T::Number(domain, units.unwrap_or_default()))
            }
            B::Sqrt | B::Exp | B::Ln | B::Cos | B::Sin | B::Erfc => Some(T::number(D::Real)),
            B::Max | B::Min => ordered.iter().find_map(|(_, e)| self.static_type(*e)).or_else(|| want.cloned()),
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
