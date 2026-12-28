use super::{Action, B, Builder, Checked, D, E, K, N, Node, Op, Slot, T, Token, V, is_expr, issue};
use millrace_numerics::Shape;
use millrace_symbols::Domain;

fn literal(n: Node<'_>) -> bool {
    let mut it = n
        .significant()
        .filter(|t| !matches!(t.token_kind(), Some(Token::LeftParen | Token::RightParen | Token::Minus)));

    it.next().is_some_and(|t| matches!(t.kind(), K::Integer | K::Decimal)) && it.next().is_none()
}

impl<'a> Builder<'_, 'a> {
    pub(super) fn value(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        if self.depth >= 96 {
            return Err(issue(n, E::ResourceLimit));
        }

        if self.depth == 0 {
            self.snapshot_reads = n.descendants().any(|e| e.kind() == K::Assign);
        }

        self.depth += 1;

        let r = self.inner(n, want);

        self.depth -= 1;

        r
    }

    fn inner(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let mut parts = n.parts();
        let first = parts.next().ok_or_else(|| issue(n, E::Missing))?;

        match n.kind() {
            K::Postfix => self.postfix(n, want),
            K::Conditional => {
                let mut xs = n.parts().filter(|x| is_expr(*x));
                let g = self.expect(xs.next().unwrap(), &T::Bool)?;

                self.conditional(n, g, xs.next().unwrap(), xs.next().unwrap(), want)
            }
            K::Unary => {
                let x = parts.next().unwrap();

                if first.token_kind() == Some(Token::Minus)
                    && literal(x)
                    && x.trimmed().replace('_', "") == "9223372036854775808"
                    && want.is_none_or(|t| t.domain() == Some(D::Int))
                {
                    return Ok(self.emit(
                        n,
                        want.cloned().unwrap_or_else(|| T::number(D::Int)),
                        Op::Literal(V::Num(N::Int(i64::MIN))),
                    ));
                }

                let v = self.value(x, want)?;

                self.apply(
                    n,
                    if first.token_kind() == Some(Token::Not) {
                        B::Not
                    } else {
                        B::Neg
                    },
                    &[v],
                )
            }
            K::And | K::Or => {
                let mut previous = self.expect(first, &T::Bool)?;

                while let Some(op) = parts.next() {
                    let rhs = parts.next().unwrap();
                    let result = self.slot(T::Bool);
                    let start = self.f.body.len();
                    let next = self.expect(rhs, &T::Bool)?;

                    self.push(rhs, Action::Set(result, Op::Copy(next)));

                    let evaluate = self.f.body.split_off(start);

                    self.push(op, Action::Set(result, Op::Copy(previous)));

                    let skip = self.f.body.split_off(start);

                    let (yes, no) = if n.kind() == K::And {
                        (evaluate, skip)
                    } else {
                        (skip, evaluate)
                    };

                    self.push(op, Action::If { test: previous, yes, no });
                    previous = result;
                }

                Ok(previous)
            }
            K::Product | K::Sum | K::Compare | K::Power => {
                let peer = matches!(n.kind(), K::Compare | K::Sum);
                let context = want.filter(|t| matches!(t, T::Number(D::Real, _)) || peer && t.domain().is_some());
                let op = parts.next().unwrap();
                let next = parts.next().unwrap();

                let second_context = if literal(first) && next.kind() == K::Postfix {
                    self.static_type(next)
                } else {
                    None
                };

                let first_hint = second_context
                    .as_ref()
                    .filter(|t| peer || t.domain() == Some(D::Real))
                    .or(context);

                let left = self.value(first, first_hint)?;
                let mut v = self.binary(left, op, next, peer)?;

                while let Some(token) = parts.next() {
                    v = self.binary(v, token, parts.next().unwrap(), peer)?
                }

                Ok(v)
            }
            _ => Err(issue(n, E::Unexpected)),
        }
    }

    fn binary(&mut self, l: Slot, token: Node<'a>, right: Node<'a>, peer: bool) -> Checked<Slot> {
        let op = match token.token_kind() {
            Some(Token::At) => B::Contract,
            Some(Token::Solve) => B::Solve,
            Some(Token::Power) => B::Pow,
            Some(Token::Plus) => B::Add,
            Some(Token::Minus) => B::Sub,
            Some(Token::Star) => B::Mul,
            Some(Token::Slash) => B::Div,
            Some(Token::Less) => B::Lt,
            Some(Token::Greater) => B::Gt,
            Some(Token::LessEqual) => B::Le,
            Some(Token::GreaterEqual) => B::Ge,
            Some(Token::Equal) => B::Eq,
            Some(Token::NotEqual) => B::Ne,
            _ => return Err(issue(token, E::Unexpected)),
        };

        let hint = if peer {
            Some(self.ty(l).clone())
        } else if self.ty(l).domain() == Some(D::Real)
            && literal(right)
            && (op != B::Pow || right.significant().any(|t| t.kind() == K::Decimal))
        {
            Some(T::number(D::Real))
        } else {
            None
        };

        let r = self.value(right, hint.as_ref())?;

        self.apply(token, op, &[l, r])
            .map_err(|e| e.with_related(right.significant_span()))
    }

    fn conditional(
        &mut self,
        n: Node<'a>,
        test: Slot,
        left: Node<'a>,
        right: Node<'a>,
        want: Option<&T>,
    ) -> Checked<Slot> {
        let start = self.f.body.len();
        let inferred = self.static_type(right);
        let a = self.value(left, want.or(inferred.as_ref()))?;
        let ty = want.cloned().unwrap_or_else(|| self.ty(a).clone());
        let result = self.slot(ty.clone());
        let a = self.coerce(left, a, &ty)?;

        self.push(left, Action::Set(result, Op::Copy(a)));

        let yes = self.f.body.split_off(start);
        let b = self.expect(right, &ty)?;

        self.push(right, Action::Set(result, Op::Copy(b)));

        let no = self.f.body.split_off(start);

        self.push(n, Action::If { test, yes, no });

        Ok(result)
    }

    pub(super) fn static_type(&mut self, n: Node<'a>) -> Option<T> {
        if n.kind() != K::Postfix {
            return None;
        }

        let head = n.parts().next()?;

        if head.kind() == K::Lambda && n.parts().nth(1).is_none() {
            let i = self.lambda(head).ok()?;

            return Some(self.world.entries[i].signature.clone());
        }

        let key = head.text();

        if let Some(field) = n.parts().nth(1) {
            if field.kind() != K::Member || n.parts().nth(2).is_some() {
                return None;
            }

            return self
                .member(&format!("{key}.{}", field.name()?.text()))
                .map(|(_, ty)| ty.clone());
        }

        self.head_type(n, head)
    }

    pub(super) fn head_type(&mut self, n: Node<'a>, head: Node<'a>) -> Option<T> {
        let key = head.text();

        if let Some(local) = self.scope.get(key) {
            return Some(self.ty(local.slot).clone());
        }

        if let Some((_, t)) = self.member(key) {
            return Some(t.clone());
        }

        let sym = self.symbol(n, key).ok()?;
        let d = self.world.types.index.node(&sym)?;

        if matches!(d.kind(), K::Function | K::Predicate) && d.child(K::GenericList).is_none() {
            let i = self.world.instance(sym, Vec::new(), head).ok()?;

            return Some(self.world.entries[i].signature.clone());
        }

        if d.kind() != K::Constant {
            return None;
        }

        self.world
            .types
            .resolve(&sym.module, d.child(K::Type)?, &Default::default())
            .ok()
    }

    pub(super) fn number(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let ty = want.filter(|t| matches!(t, T::Number(..))).cloned().unwrap_or_else(|| {
            T::number(if n.kind() == K::Decimal {
                D::Rational
            } else {
                D::Int
            })
        });

        let T::Number(d, u) = &ty else {
            unreachable!()
        };

        let scale = u.literal_scale(n.text()).ok_or_else(|| issue(n, E::LiteralScale))?;

        let v = if *d == D::Real {
            let raw = n.text().replace('_', "");

            let x = format!("{raw}e{scale}")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| issue(n, E::Domain))?;

            N::Real(x)
        } else {
            let q = millrace_numerics::Rational::from_decimal(n.text(), scale).ok_or_else(|| issue(n, E::Domain))?;

            match d {
                Domain::Int if q.denominator() == 1 => N::Int(q.numerator()),
                Domain::Rational => N::Ratio(q),
                _ => return Err(issue(n, E::Domain)),
            }
        };

        Ok(self.emit(n, ty, Op::Literal(V::Num(v))))
    }

    pub(super) fn sequence(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let elements: Vec<_> = n.parts().filter(|x| is_expr(*x)).collect();
        let mut slots = vec![];

        let (shape, d) = match want {
            Some(T::Vector(t, axis, row)) => {
                if axis.size().is_some_and(|n| n != elements.len()) {
                    return Err(issue(n, E::TypeMismatch));
                }

                for (i, &e) in elements.iter().enumerate() {
                    slots.push(self.expect(e, t.element(i).ok_or_else(|| issue(e, E::TypeMismatch))?)?)
                }

                (
                    if *row {
                        Shape::Row(slots.len())
                    } else {
                        Shape::Column(slots.len())
                    },
                    t.domain(),
                )
            }
            Some(T::Matrix(t, rows, cols)) => {
                if rows.size().is_some_and(|m| m != elements.len()) {
                    return Err(issue(n, E::TypeMismatch));
                }

                let mut width = cols.size();

                for &e in &elements {
                    let row = e
                        .child(K::Sequence)
                        .filter(|_| e.parts().count() == 1)
                        .ok_or_else(|| issue(e, E::TypeMismatch))?;

                    let start = slots.len();

                    for x in row.parts().filter(|x| is_expr(*x)) {
                        slots.push(self.expect(x, t)?)
                    }

                    let count = slots.len() - start;

                    if *width.get_or_insert(count) != count {
                        return Err(issue(row, E::TypeMismatch));
                    }
                }

                (
                    Shape::Matrix(elements.len(), width.ok_or_else(|| issue(n, E::Missing))?),
                    t.domain(),
                )
            }
            _ => {
                let mut ty = match want {
                    Some(T::Sequence(t)) => Some((**t).clone()),
                    _ => None,
                };

                if ty.is_none()
                    && elements.iter().all(|e| literal(*e))
                    && elements.iter().any(|e| e.significant().any(|t| t.kind() == K::Decimal))
                {
                    ty = Some(T::number(D::Rational))
                }

                for e in elements {
                    let v = if let Some(t) = ty.as_ref() {
                        self.expect(e, t)?
                    } else {
                        let v = self.value(e, None)?;

                        ty = Some(self.ty(v).clone());

                        v
                    };

                    slots.push(v)
                }

                let t = ty.ok_or_else(|| issue(n, E::Missing))?;

                return Ok(self.emit(n, T::Sequence(t.into()), Op::Sequence(slots.into())));
            }
        };

        let d = d.ok_or_else(|| issue(n, E::TypeMismatch))?;

        Ok(self.emit(n, want.unwrap().clone(), Op::Array(shape, d, slots.into())))
    }
}
